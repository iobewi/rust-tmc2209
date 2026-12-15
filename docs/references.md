# References

## Normative device reference

Analog Devices / Trinamic, TMC2209 datasheet, revision 1.09, 2023-02-16, 86 pages.
[Manufacturer PDF](https://www.analog.com/media/en/technical-documentation/data-sheets/TMC2209_datasheet_rev1.09.pdf).

Use this revision for protocol, register semantics, timing and electrical calculations. Record ambiguities and errata explicitly; do not silently infer reserved-field behavior.

## Hardware qualification reference

BIGTREETECH TMC2209 V1.3-SCH, one-page schematic, supplied by the project owner. [Manufacturer repository](https://github.com/bigtreetech/BIGTREETECH-Stepper-Motor-Driver/tree/master/TMC2209/V1.3).

The supplied schematic shows R3/R5 = 0.11 ohm, R1 = 20 kohm ENN pull-up, R6 = 20 kohm PDN_UART pull-down, UART_RX on P1A.5 connected to PDN_UART and R10 unpopulated between UART_TX and UART_RX. These are board configuration facts, not generic driver defaults. P1A.4 (UART_TX) is isolated from PDN_UART with R10 unpopulated; see the bench wiring in architecture.md.

## Exact supplied reference fingerprints

| Filename | SHA-256 |
|---|---|
| tmc2209_datasheet_rev1.09.pdf | `1d9e8eed9ad2edc17b112c1d54e3c468c34102a629bc3dbf729828919a7b0893` |
| TMC2209 V1.3-SCH.pdf | `e17eac5f81e40fc0d626007d2d02d44cdbfa632e9bf54d9fc70f820c872023b1` |

Fingerprints computed from the owner-supplied PDFs. Redistribution rights have not been established; do not commit these PDFs to the public repository until permission is verified. For independent qualification obtain the exact supplied copies separately and verify SHA-256. A mismatch or missing required reference blocks the affected review.

## Informative references

- [mitchmindtree/tmc2209](https://github.com/mitchmindtree/tmc2209)
- [FrenchPOC/tmc2209-rs](https://github.com/FrenchPOC/tmc2209-rs)

Independent implementation from the normative specification; no third-party source copying is authorized by this plan.
