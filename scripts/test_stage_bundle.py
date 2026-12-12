import importlib.util
from pathlib import Path
import tempfile
import json
from unittest.mock import patch
import unittest

spec = importlib.util.spec_from_file_location("stage_bundle", Path(__file__).with_name("stage-bundle.py"))
bundle = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bundle)
extractor_spec = importlib.util.spec_from_file_location("sevenzip_sidecar", Path(__file__).with_name("7zz-sidecar.py"))
extractor = importlib.util.module_from_spec(extractor_spec)
extractor_spec.loader.exec_module(extractor)

dev_spec = importlib.util.spec_from_file_location("dev", Path(__file__).with_name("dev.py"))
dev = importlib.util.module_from_spec(dev_spec)
dev_spec.loader.exec_module(dev)


class StageBundleTests(unittest.TestCase):
    def test_native_development_command_uses_cargos_output_folder(self):
        for platform, target, suffix in [
            ("linux", "x86_64-unknown-linux-gnu", ""),
            ("darwin", "aarch64-apple-darwin", ""),
            ("win32", "x86_64-pc-windows-msvc", ".exe"),
        ]:
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as folder:
                custom = Path(folder) / "build cache"
                app = custom / "debug" / ("caskade-native" + suffix)
                source = Path(folder) / ("extractor" + suffix)
                source.write_bytes(b"verified")
                source.with_name("7z.dll").write_bytes(b"dll")

                def compile_app(command, **options):
                    self.assertEqual(command, ["cargo", "build", "--locked", "-p", "caskade-native"])
                    self.assertTrue(options["check"])
                    app.parent.mkdir(parents=True)
                    app.write_bytes(b"debug")

                with (
                    patch.object(dev.sys, "platform", platform),
                    patch.object(dev.subprocess, "check_output", return_value=json.dumps({"target_directory": str(custom)})),
                    patch.object(dev.subprocess, "run", side_effect=compile_app),
                    patch.object(dev.sidecar, "native_target", return_value=target),
                    patch.object(dev.sidecar, "prepare", return_value={"program": str(source), "target": target}),
                ):
                    self.assertEqual(dev.build(), app)
                name = "caskade-7zz" if platform == "linux" else "7zz" + suffix
                self.assertEqual(app.with_name(name).read_bytes(), b"verified")
                if suffix:
                    self.assertEqual(app.with_name("7z.dll").read_bytes(), b"dll")

    def test_native_dev_stages_the_extractor_and_windows_companion(self):
        for target, suffix in [("x86_64-unknown-linux-gnu", ""), ("aarch64-apple-darwin", ""), ("x86_64-pc-windows-msvc", ".exe")]:
            with self.subTest(target=target), tempfile.TemporaryDirectory() as folder:
                root = Path(folder)
                source = root / f"7zz-{target}{suffix}"
                source.write_bytes(b"verified extractor")
                source.chmod(0o755)
                source.with_name("7z.dll").write_bytes(b"companion")
                extractor.stage_dev({"program": str(source), "target": target}, root / "custom-target")
                staged = root / "custom-target/debug" / ("caskade-7zz" if "linux" in target else f"7zz{suffix}")
                self.assertEqual(staged.read_bytes(), source.read_bytes())
                self.assertEqual(staged.stat().st_mode, source.stat().st_mode)
                self.assertEqual(staged.with_name("7z.dll").exists(), bool(suffix))

    def test_the_bundles_use_the_committed_main_executable_name(self):
        # Installed copies' shortcuts, link handler and NSIS checks name it.
        self.assertEqual(bundle.main_binary_name(bundle.CONFIG), "caskade")

    def test_host_and_cross_builds_stage_native_under_the_main_name_in_cargos_folder(self):
        for target, host, profile, suffix in [
            (None, "x86_64-unknown-linux-gnu", "debug", ""),
            ("x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "release", ".exe"),
            ("aarch64-apple-darwin", "x86_64-apple-darwin", "release", ""),
        ]:
            with self.subTest(target=target), tempfile.TemporaryDirectory() as folder:
                build = Path(folder) / "custom-target"
                source = (build / target if target else build) / profile / f"caskade-native{suffix}"
                source.parent.mkdir(parents=True)
                source.write_bytes(b"native app")
                source.chmod(0o755)
                destination = bundle.stage(build, profile, "caskade", target, host)
                self.assertEqual(destination, source.with_name(f"caskade{suffix}"))
                self.assertEqual(destination.read_bytes(), source.read_bytes())
                self.assertEqual(destination.stat().st_mode, source.stat().st_mode)

    def test_missing_build_does_not_reuse_a_stale_executable(self):
        with tempfile.TemporaryDirectory() as folder:
            build = Path(folder) / "target"
            stale = build / "debug/caskade"
            stale.parent.mkdir(parents=True)
            stale.write_bytes(b"old app")
            with self.assertRaises(FileNotFoundError):
                bundle.stage(build, "debug", "caskade", host="x86_64-unknown-linux-gnu")
            self.assertEqual(stale.read_bytes(), b"old app")

    def test_an_unexpected_target_is_refused(self):
        with tempfile.TemporaryDirectory() as folder, self.assertRaises(ValueError):
            bundle.stage(Path(folder), "release", "caskade", "../x86_64-pc-windows-msvc")


if __name__ == "__main__":
    unittest.main()
