"""tools/leonida_launcher.py: settings, the command line and the mod list (no display, no game data).

    python -I tests/test_leonida_launcher.py -v
"""
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import leonida_launcher as launcher  # noqa: E402


def settings(**changes):
    value = dict(launcher.DEFAULTS, game_dir="D:/Games/GTA")
    value.update(changes)
    return value


class SettingsTests(unittest.TestCase):
    def test_round_trip_and_line_endings(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "sub", "launcher.json")
            launcher.save_settings(settings(dlss=False, resolution="1080", data_dir="E:/d"), path)
            with open(path, "rb") as f:
                raw = f.read()
            self.assertNotIn(b"\r", raw)
            self.assertTrue(raw.endswith(b"}\n"))
            loaded = launcher.load_settings(path)
            self.assertFalse(loaded["dlss"])
            self.assertEqual((loaded["resolution"], loaded["data_dir"]), ("1080", "E:/d"))

    def test_missing_or_broken_file_gives_defaults(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(launcher.load_settings(os.path.join(tmp, "none.json")), launcher.DEFAULTS)
            bad = os.path.join(tmp, "bad.json")
            Path(bad).write_text("{not json", encoding="utf-8")
            self.assertEqual(launcher.load_settings(bad), launcher.DEFAULTS)

    def test_wrong_types_and_unknown_keys_are_dropped(self):
        got = launcher.normalise({"dlss": "yes", "resolution": "999", "game_dir": 5, "extra": 1, "log": True})
        self.assertEqual(got["dlss"], True)
        self.assertEqual(got["resolution"], "")
        self.assertEqual(got["game_dir"], "")
        self.assertTrue(got["log"])
        self.assertNotIn("extra", got)
        self.assertEqual(launcher.normalise([1]), launcher.DEFAULTS)

    def test_game_folder_check(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertFalse(launcher.game_exe_present(tmp))
            Path(tmp, launcher.EXPECTED_EXE).write_bytes(b"")
            self.assertTrue(launcher.game_exe_present(tmp))
            self.assertFalse(launcher.game_exe_present(""))


class CommandTests(unittest.TestCase):
    def test_default_windows_command(self):
        command = launcher.play_command(settings(), repo="R", windows=True)
        self.assertEqual(command[:6], ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                                       os.path.join("R", "scripts", "play-d3d12.ps1")])
        self.assertEqual(command[6:], ["-Game", "D:/Games/GTA"])

    def test_every_option_maps_to_its_switch(self):
        command = launcher.play_command(
            settings(data_dir="E:/d", dlss=False, ray_tracing=True, smooth_motion=True, precompile=False,
                     series_x=True, quality=True, resolution="1440", capture=True, log=True),
            repo="R", windows=True)
        self.assertEqual(command[6:], ["-Game", "D:/Games/GTA", "-Data", "E:/d", "-NoDlss", "-RayTracing",
                                       "-SmoothMotion", "-NoPrecompile", "-SeriesX", "-Quality",
                                       "-Resolution", "1440", "-Capture", "-Log"])

    def test_the_newer_switches(self):
        got = launcher.switch_args(settings(series_s=True, series_x=True, dlss_mode="balanced", frame_gen=3,
                                            resolution="1080", aspect="21:9", present_scale="stretch",
                                            adapter="5070"))
        # Series S wins over Series X, and -Resolution is left out with a DLSS mode, as the script asks
        self.assertEqual(got, ["-SeriesS", "-Dlss", "balanced", "-FrameGen", "3", "-Aspect", "21:9",
                               "-PresentScale", "stretch", "-Adapter", "5070"])
        self.assertEqual(launcher.switch_args(settings(dlss=False, dlss_mode="quality", resolution="1080")),
                         ["-NoDlss", "-Resolution", "1080"])
        self.assertEqual(launcher.switch_args(settings(present_scale="stretch")), [])   # only with -Aspect

    def test_the_newer_settings_are_checked(self):
        got = launcher.normalise({"frame_gen": False, "dlss_mode": "max", "aspect": "21:9; calc", "adapter": 'a"b',
                                  "present_scale": "fill", "series_s": True, "series_x": True})
        self.assertEqual((got["frame_gen"], got["dlss_mode"], got["aspect"], got["adapter"], got["present_scale"]),
                         (0, "", "", "", ""))
        self.assertEqual((got["series_s"], got["series_x"]), (True, False))
        kept = launcher.normalise({"frame_gen": 4, "dlss_mode": "ultra", "aspect": " auto ", "adapter": "#1"})
        self.assertEqual((kept["frame_gen"], kept["dlss_mode"], kept["aspect"], kept["adapter"]),
                         (4, "ultra", "auto", "#1"))

    def test_switches_exist_in_the_script(self):
        text = (ROOT / "scripts" / "play-d3d12.ps1").read_text(encoding="utf-8")
        every = settings(dlss=False, ray_tracing=True, smooth_motion=True, precompile=False, series_x=True,
                         quality=True, resolution="720", capture=True, log=True, aspect="32:9",
                         present_scale="fit", adapter="#1", frame_gen=2)
        newer = settings(series_s=True, dlss_mode="quality", precompile_all=True)
        for arg in launcher.switch_args(every) + launcher.switch_args(newer):
            if arg.startswith("-") and arg[1:].isalpha():
                self.assertIn("$" + arg[1:], text, arg)
        self.assertIn("$Game", text)
        self.assertIn("$Data", text)

    def test_precompile_all_only_with_the_precompile(self):
        self.assertIn("-PrecompileAll", launcher.switch_args(settings(precompile_all=True)))
        off = launcher.switch_args(settings(precompile=False, precompile_all=True))
        self.assertIn("-NoPrecompile", off)
        self.assertNotIn("-PrecompileAll", off)
        self.assertNotIn("-PrecompileAll", launcher.switch_args(settings()))

    def test_linux_command(self):
        command = launcher.play_command(settings(game_dir="/g", series_x=True, dlss=False), repo="/r",
                                        windows=False)
        self.assertEqual(command, ["sh", os.path.join("/r", "scripts", "play-linux.sh"),
                                   os.path.join("/g", launcher.EXPECTED_EXE), "--series-x"])

    def test_no_game_folder_is_refused(self):
        with self.assertRaises(ValueError):
            launcher.play_command(settings(game_dir="  "), windows=True)

    def test_tools(self):
        self.assertEqual(launcher.tool_command("get_dlss", repo="R", windows=True)[:2], ["cmd", "/c"])
        self.assertTrue(launcher.tool_command("build", repo="R", windows=True)[-1].endswith("build-nvidia.ps1"))
        with self.assertRaises(ValueError):
            launcher.tool_command("build", windows=False)
        with self.assertRaises(ValueError):
            launcher.tool_command("nope", windows=True)

    def test_fsr_frame_generation_replaces_dlss_frame_generation(self):
        args = launcher.switch_args(settings(fsr_frame_gen=True, frame_gen=2))
        self.assertIn("-FsrFrameGen", args)
        self.assertNotIn("-FrameGen", args)
        self.assertIn("-FrameGen", launcher.switch_args(settings(frame_gen=2)))
        self.assertNotIn("-FsrFrameGen", launcher.switch_args(settings()))
        self.assertFalse(launcher.normalise({"fsr_frame_gen": "yes"})["fsr_frame_gen"])

    def test_profile_choice_round_trip(self):
        """The page's one profile choice stands for series_s and series_x; Default passes neither switch."""
        for profile in launcher.PROFILES:
            got = launcher.normalise(launcher.with_profile(settings(series_x=True), profile))
            self.assertEqual(launcher.profile_of(got), profile)
        self.assertIn("-SeriesS", launcher.switch_args(launcher.with_profile(settings(), "Series S")))
        default = launcher.switch_args(launcher.with_profile(settings(series_s=True), "Default"))
        self.assertFalse({"-SeriesS", "-SeriesX"} & set(default))

    def test_frame_choice_round_trip(self):
        for choice in launcher.FRAME_CHOICES:
            got = launcher.normalise(launcher.with_frames(settings(frame_gen=3, fsr_frame_gen=True), choice))
            self.assertEqual(launcher.frames_of(got), choice)
        self.assertEqual(launcher.with_frames(settings(), "DLSS 4x")["frame_gen"], 4)
        self.assertEqual(launcher.with_frames(settings(frame_gen=2), "nonsense")["frame_gen"], 0)

    def test_every_frame_and_profile_switch_is_in_the_script(self):
        with open(os.path.join(launcher.REPO, "scripts", "play-d3d12.ps1"), encoding="utf-8") as f:
            text = f.read()
        for name in ("$FsrFrameGen", "$SeriesS", "$SeriesX", "$Dlss", "$Adapter"):
            self.assertIn(name, text)

    def test_check_installs_nothing_and_names_the_game_folder(self):
        command = launcher.tool_command("check", repo="R", windows=True)
        self.assertEqual(command[-2:], [os.path.join("R", "scripts", "setup-pc.ps1"), "-CheckOnly"])
        self.assertEqual(launcher.tool_command("check", repo="R", windows=True, game=" G ")[-2:], ["-Game", "G"])
        with self.assertRaises(ValueError):
            launcher.tool_command("check", windows=False)

    def test_check_and_setup_scripts_exist(self):
        """The Tools page runs scripts/setup-pc.ps1 and opens Setup.bat; both take the switches used here."""
        script = os.path.join(launcher.REPO, "scripts", "setup-pc.ps1")
        with open(script, encoding="utf-8") as f:
            text = f.read()
        for switch in ("$CheckOnly", "$Game"):
            self.assertIn(switch, text)
        self.assertTrue(os.path.isfile(os.path.join(launcher.REPO, "Setup.bat")))

    def test_runtime_built_and_cargo_found(self):
        with tempfile.TemporaryDirectory() as repo, tempfile.TemporaryDirectory() as home:
            self.assertFalse(launcher.runtime_built(repo))
            target = os.path.join(repo, "d3d12", "target", "diag")
            os.makedirs(target)
            open(os.path.join(target, "leonida.exe"), "wb").close()
            self.assertTrue(launcher.runtime_built(repo))
            # cargo where rustup puts it, with a PATH that does not have it.
            with mock.patch.object(launcher.shutil, "which", return_value=None), \
                    mock.patch.dict(os.environ, {"CARGO_HOME": home}):
                self.assertFalse(launcher.cargo_found())
                os.makedirs(os.path.join(home, "bin"))
                open(os.path.join(home, "bin", "cargo.exe" if launcher.WINDOWS else "cargo"), "wb").close()
                self.assertTrue(launcher.cargo_found())

    def test_brand_name(self):
        self.assertEqual(launcher.brand_name([], {}), "Leonida")
        self.assertEqual(launcher.brand_name(["--bobsvi"], {}), "BobsVI")
        self.assertEqual(launcher.brand_name([], {"LEONIDA_BRAND": " BobsVI "}), "BobsVI")
        self.assertEqual(launcher.brand_name([], {"LEONIDA_BRAND": "other"}), "Leonida")
        self.assertIsInstance(launcher.running_as_admin(), bool)

    def test_bobsvi_bat_opens_the_launcher_under_its_name(self):
        with open(os.path.join(launcher.REPO, "BobsVI.bat"), "rb") as f:
            text = f.read().decode("ascii")
        self.assertIn('set "LEONIDA_BRAND=bobsvi"', text)
        self.assertIn('call "%~dp0Launcher.bat" %*', text)

    def test_bobsvi_settings_file(self):
        path = launcher.brand_settings_file("BobsVI")
        self.assertEqual(path, os.path.join(launcher.REPO, "profiles", "bobsvi.txt"))
        self.assertEqual(launcher.brand_settings_file("Leonida"), "")
        with open(path, "rb") as f:
            text = f.read().decode("ascii")
        lines = [line.split("#", 1)[0].strip() for line in text.splitlines()]
        settings_lines = [line for line in lines if line]
        self.assertTrue(settings_lines)
        for line in settings_lines:
            self.assertRegex(line, r"^LEONIDA_[A-Z0-9_]+=\S*$")
        command = launcher.play_command(settings(game_dir=r"C:\g"), repo=r"C:\r", windows=True, settings_file=path)
        self.assertEqual(command[command.index("-SettingsFile") + 1], path)
        self.assertNotIn("-SettingsFile", launcher.play_command(settings(game_dir=r"C:\g"), repo=r"C:\r", windows=True))
        with open(os.path.join(launcher.REPO, "scripts", "play-d3d12.ps1"), encoding="ascii") as f:
            self.assertIn("[string]$SettingsFile", f.read())

    def test_bobsvi_runs_the_play_build_once_built(self):
        """BobsVI's starts pass -Build play when d3d12/target/play/leonida.exe is there; Leonida's never do."""
        with tempfile.TemporaryDirectory() as repo:
            self.assertEqual(launcher.brand_build("BobsVI", repo), "")
            target = os.path.join(repo, "d3d12", "target", "play")
            os.makedirs(target)
            open(os.path.join(target, "leonida.exe"), "wb").close()
            self.assertTrue(launcher.play_built(repo))
            self.assertEqual(launcher.brand_build("BobsVI", repo), "play")
            self.assertEqual(launcher.brand_build("Leonida", repo), "")
            # A turbo build (build-nvidia.ps1 -Profile turbo) is never taken on its own: play stays BobsVI's.
            turbo = os.path.join(repo, "d3d12", "target", "turbo")
            os.makedirs(turbo)
            open(os.path.join(turbo, "leonida.exe"), "wb").close()
            self.assertEqual(launcher.brand_build("BobsVI", repo), "play")
        command = launcher.play_command(settings(game_dir=r"C:\g"), repo=r"C:\r", windows=True, build="play")
        self.assertEqual(command[command.index("-Build") + 1], "play")
        self.assertNotIn("-Build", launcher.play_command(settings(game_dir=r"C:\g"), repo=r"C:\r", windows=True))
        self.assertEqual(launcher.tool_command("build_play", repo="R", windows=True)[-2:], ["-Profile", "play"])
        self.assertNotIn("-Profile", launcher.tool_command("build", repo="R", windows=True))
        # The scripts take what the launcher passes.
        for path, text in ((("scripts", "play-d3d12.ps1"), "[ValidateSet('diag', 'play', 'pgo', 'turbo')][string]$Build"),
                           (("d3d12", "scripts", "build-nvidia.ps1"),
                            "[ValidateSet('diag', 'play', 'pgo', 'turbo')][string]$Profile"),
                           (("d3d12", "scripts", "play-nvidia.ps1"), "[ValidateSet('diag', 'play', 'pgo', 'turbo', 'release')]")):
            with open(os.path.join(launcher.REPO, *path), encoding="ascii") as f:
                self.assertIn(text, f.read())

    def test_state_follows_the_scripts_messages(self):
        state = "Starting"
        for line, want in (("Series S, 720p. F1 in the game: settings.\n", "Starting"),
                           ("Precompiling shaders (minutes) ...\n", "Preparing shaders"),
                           ("  1000 shaders\n", "Preparing shaders"),
                           ("log: x.log\n", "Running")):
            state = launcher.state_for_line(state, line)
            self.assertEqual(state, want, line)
        self.assertEqual(launcher.state_for_line("Starting", "Building the layer (a few minutes) ...\n"),
                         "Building the runtime")


class ModsAndPicturesTests(unittest.TestCase):
    def test_list_and_toggle_mods(self):
        with tempfile.TemporaryDirectory() as tmp:
            mod = Path(tmp, "alpha")
            mod.mkdir()
            manifest = mod / "mod.json"
            manifest.write_text(json.dumps({"name": "Alpha", "archetype_swaps": [{"from": "a_b", "to": "c_d"}]}),
                                encoding="utf-8")
            Path(tmp, "broken").mkdir()
            Path(tmp, "broken", "mod.json").write_text("{", encoding="utf-8")
            Path(tmp, "notamod").mkdir()
            rows, errors = launcher.list_mods(tmp)
            self.assertEqual([(r["folder"], r["name"], r["enabled"], r["swaps"]) for r in rows],
                             [("alpha", "Alpha", True, 1)])
            self.assertEqual(len(errors), 1)
            launcher.set_mod_enabled(rows[0]["path"], False)
            self.assertFalse(json.loads(manifest.read_text(encoding="utf-8"))["enabled"])
            self.assertNotIn(b"\r", manifest.read_bytes())
            self.assertFalse(launcher.list_mods(tmp)[0][0]["enabled"])
            self.assertEqual(launcher.list_mods(os.path.join(tmp, "missing")), ([], []))

    def test_newest_picture(self):
        with tempfile.TemporaryDirectory() as tmp:
            old, new = Path(tmp, "a", "old.png"), Path(tmp, "b", "new.png")
            old.parent.mkdir()
            new.parent.mkdir()
            old.write_bytes(b"x")
            new.write_bytes(b"x")
            Path(tmp, "note.txt").write_bytes(b"x")
            os.utime(old, (1000, 1000))
            os.utime(new, (2000, 2000))
            self.assertEqual(launcher.newest_picture([tmp]), str(new))
            self.assertIsNone(launcher.newest_picture([os.path.join(tmp, "none")]))


if __name__ == "__main__":
    unittest.main()
