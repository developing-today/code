"""Regenerate the static known-answer rows with independent Nayuki v1.8.0.

Put the verified qrcodegen.py beside this script on PYTHONPATH:
  upstream: https://github.com/nayuki/QR-Code-generator/tree/720f62bddb7226106071d4728c292cb1df519ceb/python
  qrcodegen.py Git blob: 5d84c39ef49cc92b60f029e53ca7d158b9f7da19

The Roc consumer never downloads or imports a generator at test time.
"""
from qrcodegen import QrCode, QrSegment


def emit(name, segment, version, ecc, mask):
    matrix = QrCode.encode_segments([segment], ecc,
                                    minversion=version, maxversion=version,
                                    mask=mask, boostecl=False)
    print(f"{name} : List(Str)")
    print(f"{name} = [")
    for y in range(matrix.get_size()):
        row = "".join("1" if matrix.get_module(x, y) else "0"
                      for x in range(matrix.get_size()))
        print(f'    "{row}",')
    print("]\n")


if __name__ == "__main__":
    emit("alpha", QrSegment.make_alphanumeric("HELLO WORLD"), 1, QrCode.Ecc.MEDIUM, 3)
    emit("byte_matrix", QrSegment.make_bytes("Café byte payload 123".encode("utf-8")),
         7, QrCode.Ecc.HIGH, 5)
