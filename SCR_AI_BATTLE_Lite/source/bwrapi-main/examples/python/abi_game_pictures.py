"""Writes a few of the game's command icons to TGA files: python abi_game_pictures.py <game> [side] [folder]

<game> is the game's executable (`...\\x86_64\\StarCraft.exe`) or its install folder. `native.picture_read` reads the
pictures from the install's data in this process, so no game needs to run. Each icon is the HD art scaled down to <side>
pixels (default 64; 0 keeps the largest the data holds, 128) and written as an uncompressed 32-bit TGA, which image
viewers open with its alpha, into <folder> (default: this folder).
"""

import struct
import sys
import time
from pathlib import Path

from bwrapi import native

abi = native.abi

MARINE, SCV, ZEALOT, DRONE = 0, 7, 65, 41


def tga(picture: native.GamePicture) -> bytes:
    header = struct.pack("<BBBHHBHHHHBB", 0, 0, 2, 0, 0, 0, 0, 0, picture.width, picture.height, 32, 8 | 0x20)
    pixels = bytearray(picture.rgba)
    pixels[0::4], pixels[2::4] = picture.rgba[2::4], picture.rgba[0::4]
    return header + bytes(pixels)


def main() -> None:
    if len(sys.argv) not in (2, 3, 4):
        sys.exit("usage: python abi_game_pictures.py <game> [side] [folder]")
    game = sys.argv[1]
    side = int(sys.argv[2]) if len(sys.argv) > 2 else 64
    folder = Path(sys.argv[3]) if len(sys.argv) > 3 else Path(__file__).resolve().parent
    started = time.perf_counter()
    pictures = native.picture_read(game, abi.GAME_IMAGE_COMMAND_ICON, [MARINE, SCV, ZEALOT, DRONE], max_side=side)
    print(f"read {len(pictures)} icons in {(time.perf_counter() - started) * 1000:.1f} ms")
    for picture in pictures:
        if picture.status != abi.STATUS_OK:
            print(f"icon {picture.id}: status {picture.status}")
            continue
        path = folder / f"icon_{picture.id}.tga"
        path.write_bytes(tga(picture))
        print(f"{path}: {picture.width} x {picture.height}")


if __name__ == "__main__":
    main()
