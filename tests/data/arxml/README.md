# ARXML sample data

These files are AUTOSAR XML samples used by `arotree`'s tests and as demo
input. They live under `tests/data`, the usual location for Rust test fixtures.

## `autosar/`

Official AUTOSAR sample material:

- `AUTOSAR_CP_EXP_ModelingShowCases/` — Modeling Show Cases examples (R25-11)
- `AUTOSAR_WorkflowExample/` — the AUTOSAR workflow example (R25-11)

These files are supplied by AUTOSAR and are **not** part of `arotree`'s own
source code. Please read `_disclaimer.txt` in the sample directories: the
material is provided for informational purposes and must not be modified. Keep
the original folder structure and disclaimer files intact.

## `demo/`

`Demo.arxml` and `DemoTypes.arxml` are original samples written for this
project. They contain a small door-controller model with cross-file references,
so loading the whole directory demonstrates cross-file reference resolution:

```sh
cargo run -- tests/data/arxml/demo
```

## `bases/`

`ReferenceBases.arxml` is an original fixture for AUTOSAR reference bases. It
exercises relative references such as
`<COMPU-METHOD-REF BASE="CompuMethods">A1</COMPU-METHOD-REF>` together with the
enclosing package's `REFERENCE-BASES`.

## `comspec/`

`ComSpec.arxml` is an original fixture for SWC port com-spec containers. It
keeps `PROVIDED-COM-SPECS` and `NONQUEUED-SENDER-COM-SPEC` as nested nodes in
the logical view instead of flattening their properties into the port.

## `cantools/`

Taken from the [cantools](https://github.com/cantools/cantools) test suite,
which is distributed under the MIT license (Copyright (c) 2015-2019 Erik
Moqvist):

- `ecu-extract-4.2.arxml`
- `system-4.2.arxml`
- `system-dangling-reference-4.2.arxml` (contains an intentionally broken
  reference, useful for testing reference diagnostics)

Source: <https://github.com/cantools/cantools/tree/master/tests/files/arxml>

## `telehan/`

Taken from the [telehan/autosar-arxml](https://github.com/telehan/autosar-arxml)
examples, which are distributed under the MIT license:

- `DataTypes.arxml`
- `PortInterfaces.arxml`
- `Constants.arxml`

These are AUTOSAR 3 style files and are useful for checking that the viewer
also accepts older ARXML documents.
