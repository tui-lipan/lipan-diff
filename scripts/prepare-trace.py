#!/usr/bin/env python3
"""Convert a sequential editing-traces JSON file to UTF-8 byte ranges."""

import gzip
import json
import struct
import sys
from pathlib import Path


def prepare(source, target):
    with gzip.open(source, "rt", encoding="utf-8") as file:
        data = json.load(file)
    text = data["startContent"]
    with target.open("xb") as out:
        def number(n):
            out.write(struct.pack("<I", n))

        def string(s):
            encoded = s.encode()
            number(len(encoded))
            out.write(encoded)

        out.write(b"LDT1")
        string(text)
        number(len(data["txns"]))
        for txn in data["txns"]:
            number(len(txn["patches"]))
            for pos, deleted, inserted in txn["patches"]:
                if not 0 <= pos <= pos + deleted <= len(text):
                    raise ValueError("invalid code point range")
                prefix = text[:pos]
                start = len(prefix.encode())
                number(start)
                number(start + len(text[pos:pos + deleted].encode()))
                string(inserted)
                text = prefix + inserted + text[pos + deleted:]
        if text != data["endContent"]:
            raise ValueError("trace replay did not reproduce endContent")
        string(text)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("usage: prepare-trace.py INPUT.json.gz OUTPUT.ldt")
    prepare(Path(sys.argv[1]), Path(sys.argv[2]))
