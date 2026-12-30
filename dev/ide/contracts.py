"""Run both Rust editor contracts with code from the final VSIX and plugin ZIP."""
from __future__ import annotations

from argparse import ArgumentParser
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from packages import (
    JET, JET_NAME, ROOT, STUDIO, STUDIO_NAME, check_jetbrains, check_studio, contents, require,
)


def driver_classes(combined):
    required = {"mika/editor/BridgeTestKt.class", "mika/editor/Fake.class"}
    require(required <= combined.keys(), "missing Kotlin test driver")
    return {name: body for name, body in combined.items()
            if name in required or (name.startswith("mika/editor/BridgeTestKt$") and name.endswith(".class"))}


def run(command, environment):
    result = subprocess.run(command, cwd=ROOT, env=environment, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    output = result.stdout.decode("utf-8", "replace")
    if result.returncode:
        raise RuntimeError("Packaged editor test failed.\n" + output[-2500:])
    return output


def exercise(args, root):
    check_studio(contents((STUDIO / STUDIO_NAME).read_bytes()))
    bundle = contents((JET / JET_NAME).read_bytes())
    check_jetbrains(bundle, args.compiled)
    product = root / "mika-local-editor.jar"
    product.write_bytes(bundle["mika-local-editor/lib/mika-local-editor.jar"])
    driver = root / "test-only.jar"
    with ZipFile(driver, "x") as output:
        for name, body in driver_classes(contents(args.tests.read_bytes())).items():
            output.writestr(name, body)
    jars = (product, driver, args.stdlib, args.gson)
    classpath = os.pathsep.join(str(j.resolve(strict=True)) for j in jars)
    env = {**os.environ, "MIKA_TEST_PACKAGED": "1", "MIKA_TEST_JETBRAINS_CP": classpath,
           "DOTNET_CLI_TELEMETRY_OPTOUT": "1"}
    result = run(["java", "-Xmx128m", "-verbose:class", "-cp", classpath, "mika.editor.BridgeTestKt"], env)
    for name in ("Connection", "EditorSession", "Modules"):
        entry = f"mika.editor.{name} source: "
        require(any(entry in line and line.rstrip().endswith("/" + product.name) for line in result.splitlines()),
                f"the runtime did not use the packaged {name} class")
    require("JetBrains adapter tests passed" in result, "incomplete product tests")
    print("MIKA_PACKAGE_OK jetbrains", flush=True)
    command = ([args.runner.resolve(strict=True)] if args.runner else
               ["cargo", "test", "--offline", "--locked", "-p", "mika-tools", "--lib", "--"])
    result = run([*command, "--ignored", "--nocapture", "--test-threads=1",
                  "ide_bridge_visual_studio_contract", "ide_bridge_jetbrains_contract"], env)
    require("MIKA_PACKAGE_OK visual_studio" in result, "the test did not load the VSIX assembly")
    require("test result: ok. 2 passed; 0 failed; 0 ignored;" in result and
            result.count("ide_bridge_visual_studio_contract ...") == 1 and
            result.count("ide_bridge_jetbrains_contract ...") == 1, "expected both Rust editor contracts")
    print(result.rstrip())


def main():
    parser = ArgumentParser(description=__doc__)
    for key in ("compiled", "tests", "stdlib", "gson"):
        parser.add_argument("--" + key, required=True, type=Path)
    parser.add_argument("--runner", type=Path, help="existing mika-tools libtest executable instead of Cargo")
    args = parser.parse_args()
    with TemporaryDirectory(prefix="mika-adapter-") as folder:
        exercise(args, Path(folder))


if __name__ == "__main__":
    main()
