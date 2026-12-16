import importlib.util
import pathlib
import tempfile
import unittest
from unittest.mock import patch

ROOT = pathlib.Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location('release_version', ROOT / 'tools/release_version.py')
versioning = importlib.util.module_from_spec(spec)
spec.loader.exec_module(versioning)

class VersionTest(unittest.TestCase):
    def test_release_increment_resets_lower_components(self):
        with tempfile.TemporaryDirectory() as folder:
            path = pathlib.Path(folder) / '__init__.py'
            path.write_text("__version__='1.2.3'\n")
            with patch.object(versioning, 'SOURCE', path):
                self.assertEqual(versioning.advance_version('patch'), '1.2.4')
                self.assertEqual(versioning.read_version(), '1.2.4')
                self.assertEqual(versioning.advance_version('minor'), '1.3.0')
                self.assertEqual(versioning.advance_version('major'), '2.0.0')

    def test_invalid_or_unrepresentable_version_preserves_source(self):
        with tempfile.TemporaryDirectory() as folder:
            path = pathlib.Path(folder) / '__init__.py'
            with patch.object(versioning, 'SOURCE', path):
                for version in ('1.2-beta','1.2.3.4','256.0.0','0.256.0','0.0.65536'):
                    path.write_text('__version__=' + repr(version) + '\n')
                    with self.assertRaises(ValueError):
                        versioning.read_version()
                path.write_text("__version__='255.1.2'\n")
                with self.assertRaises(ValueError):
                    versioning.advance_version('major')
                self.assertEqual(versioning.read_version(), '255.1.2')
