#!/usr/bin/env python3
"""Exercise real az input, disk I/O, and raw-mode cleanup on a POSIX PTY."""
import errno
import fcntl
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
import unittest

BINARY = Path(sys.argv.pop(1) if len(sys.argv) > 1 else "target/debug/az").resolve()
ANSI = re.compile(rb"\x1b\[[0-9;?]*[a-zA-Z]")


def raw_mode_fields(attrs):
    # BSD PTYs can update other kernel flags and pad unused control slots.
    # Check every field az's stty invocation changes, not opaque bookkeeping.
    def control(index):
        value = attrs[6][index]
        return value if isinstance(value, int) else value[0]

    return {
        "echo": bool(attrs[3] & termios.ECHO),
        "canonical": bool(attrs[3] & termios.ICANON),
        "signals": bool(attrs[3] & termios.ISIG),
        "xon": bool(attrs[0] & termios.IXON),
        "xoff": bool(attrs[0] & termios.IXOFF),
        "min": control(termios.VMIN),
        "time": control(termios.VTIME),
    }


class Terminal:
    def __init__(self, root, *args, columns=80, environment=None):
        self.master, self.slave = pty.openpty()
        self.original = termios.tcgetattr(self.slave)
        self.proc = None
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, columns, 0, 0))
        env = dict(os.environ, AZ_NO_UPDATE_CHECK="1", XDG_STATE_HOME=str(root / "state"), TERM="xterm-256color")
        for key, value in (environment or {}).items():
            if value is None:
                env.pop(key, None)
            else:
                env[key] = value
        # The editor normally inherits a terminal owned by the shell. If the
        # editor owns the controlling session, Darwin revokes the slave as
        # soon as it exits, before we can inspect the restored settings.
        self.proc = subprocess.Popen(
            [BINARY, *args], stdin=self.slave, stdout=self.slave, stderr=self.slave,
            cwd=root, env=env, start_new_session=True,
        )
        self.buffer = b""

    def __enter__(self):
        return self

    def __exit__(self, *_):
        try:
            if self.proc.poll() is None:
                try:
                    os.killpg(self.proc.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                self.wait_for_exit()
        finally:
            termios.tcsetattr(self.slave, termios.TCSANOW, self.original)
            os.close(self.slave)
            os.close(self.master)

    def wait_for(self, needle, timeout=5):
        needle = needle.encode() if isinstance(needle, str) else needle
        deadline = time.monotonic() + timeout
        while needle not in ANSI.sub(b"", self.buffer):
            if not select.select([self.master], [], [], max(0, deadline - time.monotonic()))[0]:
                raise AssertionError(f"Didn't see {needle!r}: {ANSI.sub(b'', self.buffer)[-1100:]!r}")
            self.buffer += os.read(self.master, 65536)
        plain = ANSI.sub(b"", self.buffer)
        self.buffer = plain[plain.index(needle) + len(needle):]

    def send(self, data, wait=None):
        self.buffer = b""
        while select.select([self.master], [], [], 0)[0]:
            os.read(self.master, 65536)
        os.write(self.master, data)
        if wait is not None:
            self.wait_for(wait)

    def quit(self):
        self.send(b"\x11")
        assert self.wait_for_exit() == 0
        self.assert_restored()

    def wait_for_exit(self, timeout=5):
        # Keep consuming terminal output during shutdown. poll() uses
        # waitpid, including on macOS where a timed wait may use kqueue.
        deadline = time.monotonic() + timeout
        output = b""
        while self.proc.poll() is None:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise AssertionError(f"az did not exit: {ANSI.sub(b'', output)[-400:]!r}")
            if select.select([self.master], [], [], min(0.05, remaining))[0]:
                try:
                    output = (output + os.read(self.master, 65536))[-4096:]
                except OSError as error:
                    if error.errno != errno.EIO:
                        raise
        return self.proc.returncode

    def wait_idle(self, predicate, timeout=5):
        deadline = time.monotonic() + timeout
        while not predicate() and time.monotonic() < deadline:
            if select.select([self.master], [], [], 0.05)[0]:
                os.read(self.master, 65536)
        assert predicate()

    def assert_restored(self):
        before = raw_mode_fields(self.original)
        after = raw_mode_fields(termios.tcgetattr(self.slave))
        assert after == before, f"terminal modes not restored: before={before}, after={after}"


class TerminalTests(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory(prefix="az-test-")
        self.addCleanup(self.scratch.cleanup)
        self.root = Path(self.scratch.name)
        self.file = self.root / "note.txt"

    def test_home_and_compact_tab_bar_do_not_require_dismissing_a_popup(self):
        with Terminal(self.root, ".", columns=40) as ui:
            ui.wait_for("Recent files")
            ui.quit()
        self.file.write_text("Foo foo\n")
        with Terminal(self.root, self.file, columns=40) as ui:
            ui.wait_for("1:note.txt")
            ui.send(b"\x06", "Find")
            ui.send(b"foo", "1 of 2")
            ui.send(b"\r", "2 of 2")
            ui.send(b"\t", "Aa:off")
            ui.send(b" ", "1 of 1")
            ui.send(b"\x1b", "1:note.txt")
            ui.quit()

    def test_save_preserves_links_and_clean_buffers_reload(self):
        self.file.write_text("original\n")
        alias = self.root / "alias.txt"
        alias.symlink_to(self.file.name)
        with Terminal(self.root, alias) as ui:
            ui.wait_for("1:alias.txt")
            self.file.write_text("from disk\n")
            ui.wait_for("from disk")
            ui.send(b"X", "Xfrom disk")
            ui.send(b"\x13", "Saved alias.txt")
            self.assertTrue(alias.is_symlink())
            self.assertEqual(self.file.read_text(), "Xfrom disk\n")
            ui.quit()

    def test_dirty_conflict_and_process_group_termination(self):
        self.file.write_text("original\n")
        with Terminal(self.root, self.file) as ui:
            ui.wait_for("1:note.txt")
            ui.send(b"X", "Xoriginal")
            self.file.write_text("external edit\n")
            ui.send(b"\x13", "Compare with disk")
            self.assertEqual(self.file.read_text(), "external edit\n")
            os.killpg(ui.proc.pid, signal.SIGTERM)
            self.assertEqual(ui.wait_for_exit(), -signal.SIGTERM)
            deadline = time.monotonic() + 5
            while raw_mode_fields(termios.tcgetattr(ui.slave)) != raw_mode_fields(ui.original) and time.monotonic() < deadline:
                time.sleep(0.02)
            ui.assert_restored()

    def test_pending_update_check_does_not_block_opening_or_editing(self):
        self.file.write_text("original\n")
        tools = self.root / "tools"
        tools.mkdir()
        curl = tools / "curl"
        curl.write_text('#!/bin/sh\nwhile [ ! -f "$AZ_TEST_CURL_READY" ]; do sleep 0.05; done\nprintf \'[package]\\nversion = "99.1.0"\\n\'\n')
        curl.chmod(0o755)
        ready = self.root / "update-result"
        environment = {
            "AZ_TEST_CURL_READY": str(ready),
            "AZ_NO_UPDATE_CHECK": None,
            "PATH": f"{tools}:{os.environ['PATH']}",
        }
        with Terminal(self.root, self.file, columns=112, environment=environment) as ui:
            ui.wait_for("1:note.txt")
            ui.send(b"X", "Xoriginal")
            ui.send(b"\x13", "Saved note.txt")
            self.assertEqual(self.file.read_text(), "Xoriginal\n")
            ready.touch()
            ui.wait_for("az 99.1.0 available")
            ui.quit()
        ready.unlink()
        with Terminal(self.root, self.file, columns=112, environment=environment) as ui:
            ui.wait_for("az 99.1.0 available")
            ui.quit()

    def test_autosave_and_independent_untitled_snapshots(self):
        self.file.write_text("original\n")
        with Terminal(self.root, "--autosave", self.file) as ui:
            ui.wait_for("1:note.txt")
            ui.send(b"A", "Aoriginal")
            ui.send(b"B", "ABoriginal")
            ui.wait_idle(lambda: self.file.read_text() == "ABoriginal\n")
            ui.send(b"\x0e", "2:Untitled")
            ui.send(b"first", "first")
            ui.send(b"\x0e", "3:Untitled")
            ui.send(b"second", "second")
            recovery = self.root / "state" / "az-rust" / "recovery"
            def has_both_snapshots():
                payloads = {p.read_text().split("---TEXT---\n", 1)[1] for p in recovery.glob("*.rec")}
                return payloads == {"first", "second"}
            ui.wait_idle(has_both_snapshots)

    def test_project_replace_shows_snapshot_and_never_changes_unselected_files(self):
        self.file.write_text("needle\n")
        other = self.root / "other.txt"
        other.write_text("needle\n" * 10020)
        with Terminal(self.root, self.file) as ui:
            ui.wait_for("1:note.txt")
            ui.send(b"\x1b[104;6u", "Replace in Folder")
            ui.send(b"needle", "10000+ matches")
            ui.send(b"\t", "Replace")
            ui.send(b"value", "value")
            ui.send(b"\r", "Apply 10000 edits in 2 files")
            ui.send(b"\r", "before / after")
            ui.wait_for("L1 + value")
            self.assertEqual(self.file.read_text(), "needle\n")
            ui.send(b"\x1b", "Apply 10000 edits in 2 files")
            ui.send(b"\x1b[B", "other.txt")
            ui.send(b" ", "Apply 1 edits in 1 files")
            ui.send(b"\x1b[H", "Apply 1 edits in 1 files")
            ui.send(b"\r", "Replaced 1 in 1")
            self.assertEqual(self.file.read_text(), "value\n")
            self.assertEqual(other.read_text().count("needle"), 10020)
            ui.send(b"\x1b", "1:note.txt")
            ui.quit()


if __name__ == "__main__":
    unittest.main()
