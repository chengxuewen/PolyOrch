#!/usr/bin/env python3
"""Rewrite RPATH/RUNPATH strings in an ELF64 executable/shared object in place.

Usage: elf_rpath.py <file> <new-rpath> [<file> <new-rpath> ...]

Only replaces existing DT_RPATH/DT_RUNPATH entries; it never adds new entries.
This avoids requiring patchelf/chrpath in the example toolchain and is used
after link steps that inject build-machine paths (conda/compiler specs).
"""
import struct
import sys


def patch(path: str, new_rpath: str) -> None:
    data = bytearray(open(path, "rb").read())
    if data[:4] != b"\x7fELF" or data[4] != 2 or data[5] != 1:
        raise SystemExit(f"{path}: unsupported non-ELF64 little-endian file")
    (e_phoff,) = struct.unpack_from("<Q", data, 32)
    e_phentsize, e_phnum = struct.unpack_from("<HH", data, 54)
    loads = []
    dynamic = None
    for i in range(e_phnum):
        off = e_phoff + i * e_phentsize
        p_type, _p_flags, p_offset, p_vaddr, _p_paddr, p_filesz, p_memsz, _p_align = struct.unpack_from(
            "<IIQQQQQQ", data, off
        )
        if p_type == 1:  # PT_LOAD
            loads.append((p_vaddr, p_filesz, p_offset))
        elif p_type == 2:  # PT_DYNAMIC
            dynamic = (p_offset, p_filesz)
    if dynamic is None:
        return

    def vaddr_to_off(addr: int) -> int:
        for vaddr, filesz, offset in loads:
            if vaddr <= addr < vaddr + filesz:
                return offset + (addr - vaddr)
        raise SystemExit(f"{path}: dynamic address 0x{addr:x} not in PT_LOAD")

    entries = []
    off = dynamic[0]
    end = dynamic[0] + dynamic[1]
    while off + 16 <= end:
        tag, val = struct.unpack_from("<qQ", data, off)
        entries.append((off, tag, val))
        if tag == 0:
            break
        off += 16
    strtab_addr = next((val for _o, tag, val in entries if tag == 5), None)
    if strtab_addr is None:
        raise SystemExit(f"{path}: missing DT_STRTAB")
    strtab_off = vaddr_to_off(strtab_addr)
    wanted = new_rpath.encode("utf-8")
    found = 0
    for entry_off, tag, val in entries:
        if tag not in (15, 29):  # DT_RPATH, DT_RUNPATH
            continue
        start = strtab_off + val
        stop = data.index(0, start)
        if len(wanted) > stop - start:
            raise SystemExit(
                f"{path}: new rpath {new_rpath!r} does not fit in existing string slot"
            )
        data[start : stop + 1] = wanted + b"\x00" * (stop - start + 1 - len(wanted))
        found += 1
    if found:
        open(path, "wb").write(data)


def main(argv):
    if len(argv) < 3 or len(argv) % 2 == 0:
        print("usage: elf_rpath.py <file> <new-rpath> [<file> <new-rpath> ...]", file=sys.stderr)
        return 2
    for i in range(1, len(argv), 2):
        patch(argv[i], argv[i + 1])
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
