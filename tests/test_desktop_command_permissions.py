"""Keep registered desktop IPC commands reachable through the main-window ACL."""
import json
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]


class DesktopCommandPermissions(unittest.TestCase):
    def test_registered_commands_have_manifest_and_main_window_permissions(self):
        desktop = ROOT / 'crates/desktop'
        source = (desktop / 'src/lib.rs').read_text(encoding='utf-8')
        handler = source.split('tauri::generate_handler![', 1)[1].split(']', 1)[0]
        commands = {name.strip().split('::')[-1] for name in handler.split(',') if name.strip()}
        build = (desktop / 'build.rs').read_text(encoding='utf-8')
        declaration = build.split('AppManifest::new().commands(&[', 1)[1].split(']', 1)[0]
        declared = set(re.findall(r'"([a-z_]+)"', declaration))
        self.assertEqual(commands, declared)
        main = json.loads((desktop / 'capabilities/main.json').read_text(encoding='utf-8'))
        self.assertEqual(main['windows'], ['main'])
        permissions = {p for p in main['permissions'] if p.startswith('allow-')}
        self.assertEqual(permissions, {'allow-' + c.replace('_', '-') for c in commands})


if __name__ == '__main__':
    unittest.main()
