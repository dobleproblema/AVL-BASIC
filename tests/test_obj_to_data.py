"""Run with python tests/test_obj_to_data.py after cargo build.

Set AVL_BASIC_EXE to override the test binary and AVL_BASIC_BLENDER to the
Blender executable to include the optional level-of-detail test.
"""

import csv
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib


ROOT = Path(__file__).resolve().parents[1]
CONVERTER = ROOT / "samples" / "obj-to-data" / "obj_to_data.py"
EXE = Path(os.environ.get("AVL_BASIC_EXE", ROOT / "target/debug/avl-basic")).absolute()
if os.name == "nt" and not EXE.suffix:
    EXE = EXE.with_suffix(".exe")


def cutout_png(indexed=False):
    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))

    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 1, 8, 3 if indexed else 6, 0, 0, 0))
    if indexed:
        png += chunk(b"PLTE", bytes([255, 0, 0, 0, 255, 0])) + chunk(b"tRNS", bytes([127, 128]))
        row = bytes([0, 0, 1])
    else:
        row = bytes([0, 255, 0, 0, 127, 0, 255, 0, 128])
    return png + chunk(b"IDAT", zlib.compress(row)) + chunk(b"IEND", b"")


class ObjToData(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(prefix="AVL OBJ ")
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.obj = self.root / "parts.obj"
        self.library = self.root / "model.bas"
        (self.root / "alpha.png").write_bytes(cutout_png())
        (self.root / "parts.mtl").write_text(
            "newmtl Leaf\nmap_Kd alpha.png\nnewmtl Wood\nKd .5 .25 .1\n", encoding="utf-8"
        )
        self.obj.write_text(
            "mtllib parts.mtl\nv 1 4 3\nv 3 4 3\nv 3 6 3\nv 1 6 3\nv 1 4 5\nv 3 4 5\n"
            "v 999 999 999\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n"
            "o Bench, left\ng Side\nusemtl Leaf\nf 1/1 2/2 3/3 4/4\n"
            "usemtl Wood\nf 2 6 3\no Stool\ng Side\nf 5 1 4\n", encoding="utf-8"
        )

    def convert(self, *args, error=False):
        result = subprocess.run(
            [sys.executable, "-B", "-S", CONVERTER, self.obj, self.library, *args],
            cwd=self.root, capture_output=True, text=True, timeout=60,
        )
        if error:
            self.assertNotEqual(result.returncode, 0)
            self.assertNotIn("Traceback", result.stderr)
            self.assertFalse(self.library.exists())
            return
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        return self.library.read_text(encoding="utf-8")

    @staticmethod
    def data(source, line):
        row = next(s for s in source.splitlines() if s.startswith(f"{line} DATA "))
        return next(csv.reader([row.split(" ", 2)[2]]))

    def test_default_and_group_split_keep_materials(self):
        source = self.convert()
        self.assertIn("FNPartCount()=2", source)
        self.assertNotIn("LoadBounds", source)
        self.assertNotIn(" AS RGBA", source)
        self.assertEqual(self.data(source, 1004)[:3], ["1", "4", "3"])
        self.assertEqual((self.root / self.data(source, 1000)[0]).read_bytes(), cutout_png())
        grouped = self.convert("--split", "groups", "--scale", "2")
        self.assertIn("FNPartCount()=2", grouped)
        self.assertEqual(self.data(grouped, 1001)[2:4], ["Side", "Wood"])
        self.assertEqual(self.data(grouped, 999)[4:], ["2", "8", "6", "6", "12", "10"])

    def test_fit_whole_model_and_individual_bounds(self):
        source = self.convert("--center", "--ground", "--height", "4", "--split", "objects")
        self.assertIn("FNPartCount()=3", source)
        self.assertEqual(self.data(source, 999)[4:], ["-2", "0", "-2", "2", "4", "2"])
        self.assertEqual(self.data(source, 1000)[2:4], ["Bench, left", "Leaf"])
        self.assertEqual(self.data(source, 1001)[2:4], ["Bench, left", "Wood"])
        self.assertEqual(self.data(source, 1002)[2:], ["Stool", "Wood", "-2", "0", "-2", "-2", "4", "2"])

    def test_fit_axes_and_ungrouped_bounds(self):
        self.obj.write_text("v 0 0 0\nv 1 0 0\nv 0 2 4\nf 1 2 3\n", encoding="utf-8")
        for axis, dimensions in [("--width", [4, 8, 16]), ("--height", [2, 4, 8]), ("--depth", [1, 2, 4])]:
            source = self.convert("--bounds", axis, "4")
            self.assertEqual(list(map(int, self.data(source, 999)[7:])), dimensions)

    def test_invalid_options_write_nothing(self):
        for flags in [("--height", "0"), ("--scale", "nan"), ("--width", "1", "--height", "2"),
                      ("--lod", "1"), ("--lod", "-.7"), ("--blender", "unused")]:
            self.convert(*flags, error=True)
        self.obj.write_text("v 0 0 0\nv 1 0 0\nv 1 1 0\nf 1 2 3\n", encoding="utf-8")
        self.convert("--depth", "1", error=True)

    @unittest.skipUnless(EXE.is_file(), "Build AVL BASIC first or set AVL_BASIC_EXE.")
    def test_import_metadata_and_alpha_threshold(self):
        (self.root / "demo.bas").write_text(
            '10 IMPORT "model.bas" AS Model\n'
            "20 MODE 640 : MAT BASE 0 : CLG OFFSCREEN\n"
            "30 DIM B(0,0),D(WIDTH-1,HEIGHT-1),V(0,0),F(0,0),UV(0,0,0)\n"
            "40 CALL Model.LoadBounds(0,B)\n"
            "50 PRINT Model.FNObject$(1):PRINT Model.FNMaterial$(2):PRINT B(1,0)\n"
            "60 CALL Model.LoadBounds(3,B):PRINT B(1,0)\n"
            "70 CALL Model.LoadMesh(1,V,F,UV):T$=Model.FNTexture$(1)\n"
            "80 MESHCAMERA 0,0,1,0,0,-1,100:MESHPOSE 0,-1,0,0,0,0:MESHLIGHT 0,0,0,.5,0,0\n"
            "90 TMESH T$,D,V,F,UV SCENE\n"
            "100 PRINT D(300,HEIGHT/2):PRINT D(340,HEIGHT/2)\n", encoding="utf-8"
        )
        for indexed in (False, True):
            (self.root / "alpha.png").write_bytes(cutout_png(indexed))
            self.convert("--split", "objects", "--center", "--ground", "--cutout")
            result = subprocess.run(
                [EXE, "demo.bas"], cwd=self.root, env={**os.environ, "AVL_BASIC_WINDOW": "0"},
                capture_output=True, text=True, timeout=15,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertEqual(result.stdout.split(), ["Bench,", "left", "Wood", "1", "-1", "0", "0.5"])

    @unittest.skipUnless(os.environ.get("AVL_BASIC_BLENDER"), "Set AVL_BASIC_BLENDER to run --lod.")
    def test_blender_lod(self):
        self.obj.write_text(
            "mtllib parts.mtl\nusemtl Leaf\nvt .5 .5\n"
            "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\n"
            "f 4/1 3/1 2/1 1/1\nf 5/1 6/1 7/1 8/1\nf 1/1 2/1 6/1 5/1\n"
            "f 3/1 4/1 8/1 7/1\nf 2/1 3/1 7/1 6/1\nf 4/1 1/1 5/1 8/1\n", encoding="utf-8"
        )
        source = self.convert("--bounds", "--ground", "--lod", ".5", "--blender", os.environ["AVL_BASIC_BLENDER"])
        self.assertEqual(self.data(source, 999)[5], "0")
        nv, nf = map(int, self.data(source, 1002))
        self.assertTrue(0 < nf < 12)
        self.assertEqual(self.data(source, 1003 + nv + nf), ["1", "0.5"])


if __name__ == "__main__":
    unittest.main()
