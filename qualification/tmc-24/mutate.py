#!/usr/bin/env python3
"""Run representative mutations in disposable copies, never in the supplied trees.

Usage: python3 mutate.py BASELINE CANDIDATE OUTPUT_DIRECTORY
Baseline must be the clean qualified source, candidate the reviewed source.
A build error, timeout, or missing test is not a detected mutation.
"""
import csv
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

# id, relative path, baseline (from, to), candidate override, new oracle filter
MUTATIONS = [
    ('M01-crc', 'src/crc.rs', ('crc ^= 0x07;', 'crc ^= 0x09;'), None, 'tmc24_literal_uart_vectors'),
    ('M02-mask', 'src/registers/mod.rs', ('write_mask: 0x000001ff,', 'write_mask: 0x000001fe,'), None, 'tmc24_write_masks_from_register_tables'),
    ('M03-shift', 'src/registers/mod.rs', ('(self.0 & !0x00000008) | (bits << 3)', '(self.0 & !0x00000008) | (bits << 4)'), None, 'tmc24_write_masks_from_register_tables'),
    ('M04-round', 'src/helpers/mod.rs', ('if r >= self.denominator.div_ceil(2)', 'if r > self.denominator.div_ceil(2)'), None, 'tmc24_physical_vectors_and_rounding_boundaries'),
    ('M05-stage-extra', 'src/transport.rs', ('remaining: limit.polls,', 'remaining: limit.polls.saturating_add(1),'), None, 'tmc24_echo_modes_and_stage_caps'),
    ('M06-reserve-extra', 'src/bus.rs', ('self.remaining -= polls;', 'self.remaining -= polls.saturating_sub(1);'), None, 'tmc24_budget_boundaries_and_actual_calls'),
    ('M07-state', 'src/bus.rs', ('self.state = if result.is_ok() {\n            State::Uninitialized\n        } else {\n            State::Faulted', 'self.state = if result.is_ok() {\n            State::Faulted\n        } else {\n            State::Uninitialized'), None, 'tmc24_uncertain_write_and_recovery_budget'),
    ('M08-invalidate', 'src/bus.rs', ('shadow.accepted = None;\n                shadow.observed = None;', 'shadow.observed = None;'), ('self.valid &= !(Self::ACCEPTED | Self::OBSERVED);', 'self.valid &= !Self::OBSERVED;'), 'tmc24_public_mirror_provenance_across_epochs'),
    ('M09-node-alias', 'src/bus.rs', ('Some(self.shadows[usize::from(address.get())][slot])', 'Some(self.shadows[0][slot])'), ('Some(self.shadows[usize::from(address.get())][slot].snapshot(self.epoch))', 'Some(self.shadows[0][slot].snapshot(self.epoch))'), 'tmc24_public_mirror_provenance_across_epochs'),
    ('M10-epoch', 'src/bus.rs', None, ('[slot].snapshot(self.epoch)', '[slot].snapshot(self.epoch.wrapping_add(1))'), 'tmc24_public_mirror_provenance_across_epochs'),
    ('M11-sequence', 'src/bus.rs', None, ('sequence: self.observed_sequence,', 'sequence: self.accepted_sequence,'), 'tmc24_storage_preserves_all_validity_combinations_and_full_sequences'),
    ('M12-validity', 'src/bus.rs', None, ('self.valid |= Self::OBSERVED;', 'self.valid |= Self::ACCEPTED;'), 'tmc24_storage_preserves_all_validity_combinations_and_full_sequences'),
]


def main():
    before, after, out = map(pathlib.Path, sys.argv[1:])
    out.mkdir(parents=True, exist_ok=True)
    results = []
    env = dict(os.environ, RUSTUP_TOOLCHAIN='1.100.1')
    for variant, source in [('baseline', before), ('candidate', after)]:
        with tempfile.TemporaryDirectory(prefix=f'tmc24-{variant}-') as temp:
            repo = pathlib.Path(temp) / 'repo'
            shutil.copytree(source, repo, ignore=shutil.ignore_patterns('.git', 'target'))
            for name, file, old, override, oracle in MUTATIONS:
                edit = old if variant == 'baseline' else override or old
                if edit is None:
                    continue
                path = repo / file
                original = path.read_text()
                if original.count(edit[0]) != 1:
                    raise RuntimeError(f'{variant} {name}: mutation anchor not unique')
                path.write_text(original.replace(*edit, 1))
                command = ['cargo', 'test', '--locked']
                if variant == 'candidate':
                    # Run only the named new independent oracle, not the
                    # historical tests, to establish incremental detection.
                    command += [oracle]
                try:
                    try:
                        proc = subprocess.run(command, cwd=repo, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=90)
                        log = proc.stdout
                        status = 'DETECTED' if proc.returncode != 0 and 'test result: FAILED' in log else 'SURVIVED' if proc.returncode == 0 else 'ERROR'
                    except subprocess.TimeoutExpired as exc:
                        log = str(exc)
                        status = 'TIMEOUT'
                    (out / f'{variant}-{name}.log').write_text(log)
                    results.append((variant, name, status, oracle if variant == 'candidate' else 'historical suite'))
                    print(*results[-1], sep=',', flush=True)
                finally:
                    path.write_text(original)
    with (out / 'mutations.csv').open('w', newline='') as handle:
        writer = csv.writer(handle)
        writer.writerow(['variant', 'mutation', 'status', 'oracle'])
        writer.writerows(results)
    if any(status not in ('DETECTED', 'SURVIVED') for _, _, status, _ in results):
        raise SystemExit('incomplete mutation run')


if __name__ == '__main__':
    main()
