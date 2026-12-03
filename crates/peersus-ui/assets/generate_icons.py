#!/usr/bin/env python3
"""Generate Android's adaptive resources from the approved transparent artwork and plate colour."""
import argparse
from pathlib import Path
import re
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[3]
ARTWORK = ROOT / "assets/icon"
RES = ROOT / "android/app/src/main/res"
ANDROID = "http://schemas.android.com/apk/res/android"
SVG = "http://www.w3.org/2000/svg"
ET.register_namespace("android", ANDROID)
# Put the mark inside the launcher mask's safe zone. The Android launcher owns the background plate.
LAUNCHER_SCALE = 0.72


def android(**attributes):
    return {f"{{{ANDROID}}}{name}": value for name, value in attributes.items()}


def argb(color, opacity):
    if not re.fullmatch(r"#[0-9a-fA-F]{6}", color):
        raise ValueError(f"Expected a literal color: {color}")
    return f"#{round(float(opacity) * 255):02x}{color[1:]}"


def rounded_rectangle(element):
    a = element.attrib
    x, y, w, h = (float(a[key]) for key in ("x", "y", "width", "height"))
    rx = min(w / 2, float(a.get("rx", a.get("ry", "0"))))
    ry = min(h / 2, float(a.get("ry", a.get("rx", "0"))))
    if not rx or not ry:
        return f"M{x:g} {y:g}h{w:g}v{h:g}h{-w:g}z"
    arc = f"A{rx:g} {ry:g} 0 0 1"
    return (f"M{x + rx:g} {y:g}H{x + w - rx:g}{arc} {x + w:g} {y + ry:g}V{y + h - ry:g}"
            f"{arc} {x + w - rx:g} {y + h:g}H{x + rx:g}{arc} {x:g} {y + h - ry:g}"
            f"V{y + ry:g}{arc} {x + rx:g} {y:g}z")


def ellipse(element):
    a = element.attrib
    cx, cy = (float(a[key]) for key in ("cx", "cy"))
    rx, ry = (float(a["r"]),) * 2 if "r" in a else (float(a["rx"]), float(a["ry"]))
    return f"M{cx - rx:g} {cy:g}A{rx:g} {ry:g} 0 1 0 {cx + rx:g} {cy:g}A{rx:g} {ry:g} 0 1 0 {cx - rx:g} {cy:g}z"


TRANSFORM = re.compile(r"(translate|scale)\(([-+\d.]+)(?:[ ,]+([-+\d.]+))?\)\s*")


def groups(parent, transforms):
    # SVG applies the list as nested matrices in written order.
    while transforms:
        match = TRANSFORM.match(transforms)
        if not match:
            raise ValueError(f"Unsupported SVG transform: {transforms}")
        name, x, y = match.groups()
        attrs = android(translateX=x, translateY=y or "0") if name == "translate" else android(scaleX=x, scaleY=y or x)
        parent = ET.SubElement(parent, "group", attrs)
        transforms = transforms[match.end():]
    return parent


def shapes(group, parent):
    for element in group:
        tag = element.tag.removeprefix(f"{{{SVG}}}")
        a = element.attrib
        if tag == "g":
            if a.keys() - {"id", "transform"}:
                raise ValueError("Unsupported SVG group properties")
            shapes(element, groups(parent, a.get("transform", "")))
            continue
        if tag == "rect":
            path = rounded_rectangle(element)
        elif tag in ("circle", "ellipse"):
            path = ellipse(element)
        elif tag == "path":
            path = a["d"]
        else:
            raise ValueError(f"Unsupported SVG shape: {tag}")
        values = {"pathData": path}
        if a.get("fill", "#000000") != "none":
            values["fillColor"] = argb(a.get("fill", "#000000"), a.get("fill-opacity", "1"))
        if a.get("stroke", "none") != "none":
            values.update(strokeColor=argb(a["stroke"], a.get("stroke-opacity", "1")),
                          strokeWidth=a.get("stroke-width", "1"), strokeLineCap=a.get("stroke-linecap", "butt"),
                          strokeLineJoin=a.get("stroke-linejoin", "miter"))
        ET.SubElement(parent, "path", android(**values))


def resources():
    source = ET.parse(ARTWORK / "peersus-transparent-dark-preview.svg").getroot()
    background = ET.parse(ARTWORK / "peersus-cu-fundal-dark-preview.svg").getroot()
    plate = background.find(f"{{{SVG}}}rect[@id='plate']")
    if source.attrib.get("viewBox") != "0 0 512 512" or plate is None:
        raise ValueError("The launcher needs the approved 512 px mark and its plate colour")
    inset = f"{256 * (1 - LAUNCHER_SCALE):g}"
    vector = ET.Element("vector", android(width="108dp", height="108dp", viewportWidth="512", viewportHeight="512"))
    group = ET.SubElement(vector, "group", android(translateX=inset, translateY=inset,
                                                  scaleX=str(LAUNCHER_SCALE), scaleY=str(LAUNCHER_SCALE)))
    shapes(source, group)
    shape = ET.Element("shape", android(shape="rectangle"))
    ET.SubElement(shape, "solid", android(color=plate.attrib["fill"]))
    adaptive = ET.Element("adaptive-icon")
    ET.SubElement(adaptive, "background", android(drawable="@drawable/ic_launcher_background"))
    ET.SubElement(adaptive, "foreground", android(drawable="@drawable/ic_launcher_foreground"))
    return {"drawable/ic_launcher_foreground.xml": vector, "drawable/ic_launcher_background.xml": shape,
            "mipmap-anydpi-v26/ic_launcher.xml": adaptive}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    for relative, element in resources().items():
        dest = RES / relative
        ET.indent(element, space="  ")
        data = ET.tostring(element, encoding="utf-8", xml_declaration=True)
        if args.check:
            if not dest.is_file() or dest.read_bytes() != data:
                parser.error(f"Generated resource is stale: {relative}")
        elif not dest.is_file() or dest.read_bytes() != data:
            dest.write_bytes(data)


if __name__ == "__main__":
    main()
