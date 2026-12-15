# References

## Normative device reference

Analog Devices / Trinamic, TMC2209 datasheet, revision 1.09, 2023-02-16, 86 pages.
[Manufacturer PDF](https://www.analog.com/media/en/technical-documentation/data-sheets/TMC2209_datasheet_rev1.09.pdf).

Use this revision for protocol, register semantics, timing and electrical calculations. Record ambiguities and errata explicitly; do not silently infer reserved-field behavior.

## Hardware qualification reference

BIGTREETECH TMC2209 V1.3-SCH, one-page schematic, supplied by the project owner. [Manufacturer repository](https://github.com/bigtreetech/BIGTREETECH-Stepper-Motor-Driver/tree/master/TMC2209/V1.3).

The supplied schematic shows R3/R5 = 0.11 ohm, R1 = 20 kohm ENN pull-up, R6 = 20 kohm PDN_UART pull-down, UART_RX on P1A.5 connected to PDN_UART and R10 unpopulated between UART_TX and UART_RX. These are board configuration facts, not generic driver defaults. The PDFs are not redistributed in this repository.

## Informative references

- [mitchmindtree/tmc2209](https://github.com/mitchmindtree/tmc2209)
- [FrenchPOC/tmc2209-rs](https://github.com/FrenchPOC/tmc2209-rs)

Independent implementation from the normative specification; no third-party source copying is authorized by this plan.
