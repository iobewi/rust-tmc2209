#!/usr/bin/env python3
"""Append symbol-size probes to a disposable source copy, never production.

Usage: python3 layout_probe.py DISPOSABLE_COPY
Build the copy as documented in TMC-24.md; inspect TMC24_* ELF symbols.
"""
import pathlib
import re
import sys

path = pathlib.Path(sys.argv[1]) / 'src/bus.rs'
source = path.read_text()
if 'static TMC24_' in source:
    raise SystemExit('probe already installed')
shadows = re.search(r'^    shadows: (.*),$', source, re.M)[1]
slot = re.search(r'\[\[(\w+);', shadows)[1]
types = {
    'BUS': 'Bus<()>',
    'SHADOW_PUBLIC': 'Shadow',
    'SAMPLE': 'Sample',
    'OPTION_SAMPLE': 'Option<Sample>',
    'TRANSPORT': 'Transport<()>',
    'TIMING': 'Timing',
    'SHADOWS': shadows,
    'SLOT': slot,
    'ESP_ADAPTER': "crate::adapter::esp::EspUart<'static>",
    'ESP_BUS': "Bus<crate::adapter::esp::EspUart<'static>>",
    'ESP_TRANSPORT': "Transport<crate::adapter::esp::EspUart<'static>>",
}
for label, ty in types.items():
    for name, operation in [('SIZE', 'size_of'), ('ALIGN', 'align_of')]:
        value = f'core::mem::{operation}::<{ty}>()'
        cfg = '#[cfg(feature = "esp32s3")]\n' if label.startswith('ESP_') else ''
        source += f'\n{cfg}#[used]\nstatic TMC24_{label}_{name}: [u8; {value}] = [0; {value}];\n'
path.write_text(source)
