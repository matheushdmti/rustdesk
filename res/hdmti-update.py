#!/usr/bin/env python3
"""Makes the update package of an HDMTIDesk variant, read by src/updater/hdmti.rs.

Needs the openssl command and these environment variables:
  HDMTI_UPDATE_SIGNING_KEY  Ed25519 private key, PEM
  HDMTI_UPDATE_KEY          32 bytes in base64, only for cliente: encrypts the package
"""

import argparse
import base64
import hashlib
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

SIGNATURE_CONTEXT = b'HDMTIDesk update v1\n'


def openssl(*args, data=None):
    # The arguments may carry a key, so a failure must not print them.
    result = subprocess.run(['openssl', *args], input=data, capture_output=True)
    if result.returncode != 0:
        sys.exit(f'openssl {args[0]} failed')
    return result.stdout


def encrypt(data, key, nonce):
    # The first 8 bytes of the openssl iv are the block counter.
    iv = bytes(8) + nonce
    return openssl('enc', '-chacha20', '-K', key.hex(), '-iv', iv.hex(), data=data)


def sign(data, private_key):
    with tempfile.TemporaryDirectory() as tmp:
        key_file, data_file = Path(tmp, 'key'), Path(tmp, 'data')
        key_file.write_text(private_key.strip() + '\n', newline='\n')
        data_file.write_bytes(data)
        return openssl('pkeyutl', '-sign', '-rawin', '-inkey', str(key_file), '-in', str(data_file))


def public_key(private_key):
    der = openssl('pkey', '-pubout', '-outform', 'DER',
                  data=(private_key.strip() + '\n').encode('ascii'))
    return base64.b64encode(der[-32:]).decode('ascii')


def make(exe, variant, version, build, output):
    data = Path(exe).read_bytes()
    nonce = b''
    package = data
    if variant == 'cliente':
        key = base64.b64decode(os.environ['HDMTI_UPDATE_KEY'].strip(), validate=True)
        if len(key) != 32:
            sys.exit('HDMTI_UPDATE_KEY must have 32 bytes')
        nonce = os.urandom(8)
        package = encrypt(data, key, nonce)
        if len(package) != len(data) or package == data:
            sys.exit('The package was not encrypted')
    name = f'hdmti-update-{variant}'
    manifest = json.dumps({
        'variant': variant,
        'version': version,
        'build': build,
        'tag': f'hdmti-v{version}-{build}',
        'file': f'{name}.package',
        'package_size': len(package),
        'package_sha256': hashlib.sha256(package).hexdigest(),
        'exe_size': len(data),
        'exe_sha256': hashlib.sha256(data).hexdigest(),
        'nonce': base64.b64encode(nonce).decode('ascii'),
    }).encode('ascii')
    signature = sign(SIGNATURE_CONTEXT + manifest, os.environ['HDMTI_UPDATE_SIGNING_KEY'])
    output = Path(output)
    output.mkdir(parents=True, exist_ok=True)
    (output / f'{name}.package').write_bytes(package)
    (output / f'{name}.json').write_bytes(manifest)
    (output / f'{name}.json.sig').write_bytes(base64.b64encode(signature))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--public-key', action='store_true',
                        help='print the public key of HDMTI_UPDATE_SIGNING_KEY and exit')
    parser.add_argument('--exe')
    parser.add_argument('--variant', choices=['cliente', 'suporte'])
    parser.add_argument('--version')
    parser.add_argument('--build', type=int)
    parser.add_argument('--output', default='update')
    args = parser.parse_args()
    if args.public_key:
        print(public_key(os.environ['HDMTI_UPDATE_SIGNING_KEY']))
        return
    if not (args.exe and args.variant and args.version and args.build):
        parser.error('--exe, --variant, --version and --build are required')
    make(args.exe, args.variant, args.version, args.build, args.output)


if __name__ == '__main__':
    main()
