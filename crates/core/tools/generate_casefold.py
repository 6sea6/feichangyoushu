import argparse
import hashlib
import json
import unicodedata


def generated_files():
    if unicodedata.unidata_version != '15.0.0':
        raise SystemExit('Requires the legacy Python Unicode 15.0.0 baseline')
    mappings = []
    for codepoint in range(0x110000):
        if 0xD800 <= codepoint <= 0xDFFF:
            continue
        character = chr(codepoint)
        folded = character.casefold()
        if folded != character:
            mappings.append((codepoint, folded))
    rust = 'pub(crate) const CASEFOLD_UNICODE_VERSION: &str = "15.0.0";\n'
    rust += 'pub(crate) static CASEFOLD_MAPPING: &[(u32, &str)] = &[\n'
    for codepoint, folded in mappings:
        escaped = ''.join('\\u{' + format(ord(character), 'x') + '}' for character in folded)
        rust += '    (0x' + format(codepoint, '04X') + ', "' + escaped + '"),\n'
    rust += '];\n'
    golden = json.dumps(mappings, ensure_ascii=True, separators=(',', ':')) + '\n'
    metadata = json.dumps({
        'unicode_version': unicodedata.unidata_version,
        'mapping_count': len(mappings),
        'golden_sha256': hashlib.sha256(golden.encode('utf-8')).hexdigest(),
        'rust_sha256': hashlib.sha256(rust.encode('utf-8')).hexdigest(),
        'source': 'Python 3.12 str.casefold, Unicode 15.0.0',
    }, ensure_ascii=False, indent=2) + '\n'
    return {
        'crates/core/src/casefold_data.rs': rust,
        'crates/core/tests/fixtures/casefold-unicode15.json': golden,
        'crates/core/tests/fixtures/casefold-unicode15-metadata.json': metadata,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--patch', action='store_true', required=True)
    parser.parse_args()
    print('*** Begin Patch')
    for path, content in generated_files().items():
        print('*** Add File: ' + path)
        for line in content.splitlines():
            print('+' + line)
    print('*** End Patch')


if __name__ == '__main__':
    main()
