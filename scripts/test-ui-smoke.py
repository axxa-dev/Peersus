#!/usr/bin/env python3
"""Exercise the built demo_window in private Xvfb displays, never a desktop session.

Requires Xvfb, xdotool and Pillow with XCB. Pass --binary for a non-default build.
The optional presenters use Mesa's software drivers, not the machine's GPU.
"""
import argparse
import json
import os
from pathlib import Path
import platform
import select
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

from PIL import Image, ImageChops, ImageGrab, features

from build_layout import ROOT, artifact_directory

# Logical centres in the application's 1200 x 780 desktop window at scale 1.
TABS = {"Send": 289, "Receive": 455, "Peers": 622, "Transfers": 790}
CLOSE = (1156, 36)


def changed(a, b):
    """Count substantial content changes, ignoring the animated brand and tiny colour drift."""
    return sum(ImageChops.difference(a, b).convert("L").histogram()[18:])


def layout(body):
    """Average 8x8 tiles so a different antialiasing edge isn't mistaken for a moved row."""
    return body.convert("L").resize((body.width // 8, body.height // 8), Image.Resampling.BOX)


def stop(process):
    """Only a process started by this test, and only on failure or X server teardown."""
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)


class WindowSmoke(unittest.TestCase):
    binary = None

    def setUp(self):
        binary = self.binary or ROOT / artifact_directory("desktop", "debug") / "examples/demo_window"
        self.program = binary.resolve(strict=True)
        self.assertEqual(self.program.name, "demo_window", "only the demo-only example is allowed")
        self.assertTrue(features.check_feature("xcb"), "Pillow needs X11 support")
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="peersus-ui-smoke-")))
        # Do not inherit DISPLAY, Wayland, a session bus, user settings or renderer overrides.
        self.env = dict(PATH=os.environ["PATH"], HOME=str(self.work), XDG_RUNTIME_DIR=str(self.work),
                        WINIT_X11_SCALE_FACTOR="1", LIBGL_ALWAYS_SOFTWARE="1", LC_ALL="C")
        server = self.start(["Xvfb", "-displayfd", "1", "-screen", "0", "1280x900x24",
                             "-dpi", "96", "-nolisten", "tcp", "-noreset"], stdout=subprocess.PIPE)
        self.addCleanup(server.stdout.close)
        self.assertTrue(select.select([server.stdout], [], [], 10)[0], "Xvfb did not start")
        number = server.stdout.readline().strip()
        self.assertTrue(number.isdigit(), "Xvfb did not allocate a private display")
        self.env["DISPLAY"] = ":" + number.decode("ascii")

    def start(self, command, **options):
        options.setdefault("stderr", subprocess.DEVNULL)
        process = subprocess.Popen(command, cwd=self.work, env=self.env, start_new_session=True,
                                   **options)
        self.addCleanup(stop, process)
        return process

    def clean_exit(self, process, timeout, presenter=None):
        _, diagnostics = process.communicate(timeout=timeout)
        # The reaped window was its own session leader. Check its process group, not
        # process names: another Peersus instance may be serving real shared folders.
        with self.assertRaises(ProcessLookupError, msg="demo left a child process running"):
            os.killpg(process.pid, 0)
        if process.returncode and presenter in ("OpenGl", "Vulkan"):
            # Optional driver discovery tools are not required. Let Xen distinguish a
            # missing adapter from a broken pipeline, crash, or invalid CLI argument.
            detail = diagnostics.decode(errors="replace")
            if (f"{presenter} is not available in this build" in detail
                    or f"{presenter} adapter:" in detail):
                self.unavailable(presenter, "no compatible adapter for this window")
        self.assertEqual(process.returncode, 0, "demo window did not exit cleanly")

    def xdo(self, *args):
        return subprocess.check_output(["xdotool", *map(str, args)], env=self.env, cwd=self.work,
                                       text=True, timeout=15).strip()

    def read_page(self, tab, before=None, restore=None):
        end = time.monotonic() + 15
        previous = None
        stable_since = None
        while time.monotonic() < end:
            self.assertIsNone(self.window.poll(), "window exited during navigation")
            image = ImageGrab.grab(self.bounds, xdisplay=self.env["DISPLAY"])
            # In light mode the selected pill is tinted, the other three are neutral.
            # Sample above the labels so keyboard focus or a moving pointer cannot pass.
            tint = {}
            for name, x in TABS.items():
                rgb = image.getpixel((x, 14))
                tint[name] = max(rgb) - min(rgb)
            active = tint[tab] >= 12 and all(value <= 6 for name, value in tint.items() if name != tab)
            # The animated header and lower-corner notices are not part of the list.
            body = image.crop((20, 90, 1180, 650))
            hist = body.convert("L").histogram()
            ink, paper = sum(hist[:175]), sum(hist[210:])
            delta = changed(before, body) if before else 0
            residual = changed(restore, layout(body)) if restore is not None else 0
            if active and ink > 3000 and paper > 40000 and (before is None or delta > 5000) and residual < 25:
                # The GPU may present the same intermediate fade frame twice. Require
                # a stable list before using it as a reference for the reverse wheel.
                if previous is None or changed(previous, body) >= 750:
                    previous, stable_since = body, time.monotonic()
                elif tab != "Peers" or time.monotonic() - stable_since >= 0.25:
                    return body, delta
            else:
                previous = None
            time.sleep(0.04)  # Poll presentation, not an assumed animation duration.
        self.fail(f"{tab} not presented: tint={tint}, ink={ink}, paper={paper}, "
                  f"changed={delta}, scroll residual={residual} tiles")

    def exercise(self, driver):
        command = [self.program, "--demo", "--demo-theme=light", "--demo-page=send",
                   "--demo-peers=20", "--demo-transfers=24", f"--demo-renderer={driver.lower()}"]
        # The timed probe reports the actual presenter. Run the same exact selection
        # interactively afterwards: its only normal exit is our click on Close.
        report = self.work / "probe.json"
        probe = self.start([*command, "--demo-probe=1", f"--demo-probe-out={report}"],
                           stderr=subprocess.PIPE)
        self.clean_exit(probe, 45, driver)
        result = json.loads(report.read_text())
        self.assertNotIn("error", result)
        self.assertEqual(result["window"]["graphics_driver"], driver)
        self.window = self.start(command)
        handle = self.xdo("search", "--onlyvisible", "--sync", "--all", "--pid", self.window.pid,
                          "--name", "^Peersus$")
        self.assertTrue(handle.isdigit(), "expected one visible demo window")
        geometry = self.xdo("getwindowgeometry", "--shell", handle)
        g = dict(line.split("=", 1) for line in geometry.splitlines())
        x, y, w, h = (int(g[key]) for key in ("X", "Y", "WIDTH", "HEIGHT"))
        self.assertEqual((w, h), (1200, 780))
        self.bounds = (x, y, x + w, y + h)
        mouse = ("mousemove", "--window", handle)
        body, _ = self.read_page("Send")
        changes = []
        for tab in ("Receive", "Peers", "Transfers"):
            self.xdo(*mouse, TABS[tab], 36, "click", 1)
            body, delta = self.read_page(tab, body)
            changes.append(delta)
            if tab == "Peers":
                self.xdo(*mouse, 600, 520, "click", "--repeat", 8, "--delay", 30, 5)
                scrolled, scroll_delta = self.read_page(tab, body)
                original = layout(body)
                self.assertGreater(changed(original, layout(scrolled)), 250, "wheel did not move rows")
                self.xdo(*mouse, 600, 520, "click", "--repeat", 16, "--delay", 30, 4)
                body, _ = self.read_page(tab, scrolled, restore=original)
        self.xdo(*mouse, *CLOSE, "click", 1)
        self.clean_exit(self.window, 15)
        print(f"{driver}: PASS Send -> Receive -> Peers -> Transfers; changed pixels {changes}; "
              f"wheel {scroll_delta}, restored; exit 0, no children", flush=True)

    def unavailable(self, driver, reason):
        print(f"{driver}: not available ({reason})", flush=True)
        self.skipTest(reason)

    def test_software(self):
        self.exercise("Software")

    def test_opengl(self):
        if shutil.which("glxinfo"):
            info = subprocess.run(["glxinfo", "-B"], cwd=self.work, env=self.env, capture_output=True,
                                  text=True, timeout=15)
            if info.returncode or not any(name in info.stdout.lower() for name in ("llvmpipe", "softpipe")):
                self.unavailable("OpenGl", "no Mesa software OpenGL driver")
        self.exercise("OpenGl")

    def test_vulkan(self):
        drivers = [Path(base) / "vulkan/icd.d" / name for base in ("/usr/share", "/etc", "/usr/local/share")
                   for name in (f"lvp_icd.{platform.machine()}.json", "lvp_icd.json")]
        manifest = next((path for path in drivers if path.is_file()), None)
        if not manifest:
            self.unavailable("Vulkan", "no lavapipe ICD")
        self.env["VK_DRIVER_FILES"] = self.env["VK_ICD_FILENAMES"] = str(manifest)
        if shutil.which("vulkaninfo"):
            info = subprocess.run(["vulkaninfo", "--summary"], cwd=self.work, env=self.env,
                                  capture_output=True, text=True, timeout=20)
            if info.returncode or "PHYSICAL_DEVICE_TYPE_CPU" not in info.stdout:
                self.unavailable("Vulkan", "lavapipe did not expose a software device")
        self.exercise("Vulkan")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, help="built demo_window example")
    options, remaining = parser.parse_known_args()
    WindowSmoke.binary = options.binary
    unittest.main(argv=[sys.argv[0], *remaining], verbosity=0)
