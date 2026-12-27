"""Checks IFC files with IfcOpenShell: the schema, its rules, and that every shape can be built.

python ci/validate_ifc.py FILE.ifc...   Exits with 1 if anything is wrong with any of them.
"""

import sys

import ifcopenshell
import ifcopenshell.geom
import ifcopenshell.validate


def problems(path):
    ifcopenshell.get_log()
    model = ifcopenshell.open(path)
    # What it cannot read it leaves out, so the checks below would not see it.
    found = ifcopenshell.get_log().splitlines()
    logger = ifcopenshell.validate.json_logger()
    ifcopenshell.validate.validate(model, logger, express_rules=True)
    found += [f"{s.get('instance', '')} {s.get('message', s)}" for s in logger.statements]
    settings = ifcopenshell.geom.settings()
    products = [p for p in model.by_type("IfcProduct") if p.Representation]
    # A grid has lines and no body.
    lines = ifcopenshell.geom.settings()
    lines.set("dimensionality", ifcopenshell.ifcopenshell_wrapper.CURVES_SURFACES_AND_SOLIDS)
    if not products:
        found.append("there is nothing with a shape in it")
    for product in products:
        try:
            is_grid = product.is_a("IfcGrid")
            shape = ifcopenshell.geom.create_shape(lines if is_grid else settings, product).geometry
            if not (shape.edges if is_grid else shape.faces):
                found.append(f"{product}: its shape is empty")
        except RuntimeError as e:
            found.append(f"{product}: {e}")
    print(f"{path}: {len(products)} shapes, {len(found)} problems")
    return found


def main(paths):
    if not paths:
        sys.exit(__doc__)
    found = [p for path in paths for p in problems(path)]
    print("\n".join(found))
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
