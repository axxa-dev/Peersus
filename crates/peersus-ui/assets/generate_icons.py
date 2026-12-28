#!/usr/bin/env python3
"""Generate Android's icons from the one drawing of the sign, `assets/icon/peersus-mark.svg`."""
import argparse
from pathlib import Path
import re
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[3]
SIGN = ROOT / "assets/icon/peersus-mark.svg"
RES = ROOT / "android/app/src/main/res"
ANDROID = "http://schemas.android.com/apk/res/android"
SVG = "http://www.w3.org/2000/svg"
ET.register_namespace("android", ANDROID)
# On the system's own pages the sign stands on black and takes this part of the layer, which every shape of mask leaves whole.
GROUND, SHARE = "#ff000000", 0.47


def android(**attributes):
    return {f"{{{ANDROID}}}{name}": value for name, value in attributes.items()}


def argb(color, opacity):
    if not re.fullmatch(r"#[0-9a-fA-F]{6}", color):
        raise ValueError(f"Expected a literal color: {color}")
    return f"#{round(float(opacity) * 255):02x}{color[1:]}"


def circle(element):
    x, y, r = (float(element.attrib[key]) for key in ("cx", "cy", "r"))
    return f"M{x - r:g} {y:g}A{r:g} {r:g} 0 1 0 {x + r:g} {y:g}A{r:g} {r:g} 0 1 0 {x - r:g} {y:g}z"


def resources():
    source = ET.parse(SIGN).getroot()
    if source.attrib.get("viewBox") != "0 0 64 64":
        raise ValueError("The sign is drawn in a box of 64")
    flat = []
    for element in source:
        tag, a = element.tag.removeprefix(f"{{{SVG}}}"), element.attrib
        if tag not in ("path", "circle") or a.keys() - {"d", "cx", "cy", "r", "fill", "fill-opacity"}:
            raise ValueError(f"Not a flat shape: {tag} {sorted(a)}")
        flat.append(android(pathData=a["d"] if tag == "path" else circle(element),
                            fillColor=argb(a["fill"], a.get("fill-opacity", "1"))))

    def drawn(share):
        """The sign in the middle of a layer, whose margins belong to the picture: a phone may leave out an inset around it."""
        side = 64 / share
        vector = ET.Element("vector", android(width="108dp", height="108dp", viewportWidth=f"{side:g}", viewportHeight=f"{side:g}"))
        around = f"{(side - 64) / 2:g}"
        holder = vector if share == 1 else ET.SubElement(vector, "group", android(translateX=around, translateY=around))
        for shape in flat:
            ET.SubElement(holder, "path", shape)
        return vector

    # In the launcher the sign has nothing behind it: a plain picture, since an adaptive icon always has a ground.
    launcher = ET.Element("inset", android(drawable="@drawable/ic_launcher_foreground", inset="0dp"))
    # Settings and notifications put a ground behind every icon, and choose white for one that brings none: this one brings black.
    ground = ET.Element("shape", android(shape="rectangle"))
    ET.SubElement(ground, "solid", android(color=GROUND))
    application = ET.Element("adaptive-icon")
    ET.SubElement(application, "background", android(drawable="@drawable/ic_application_background"))
    ET.SubElement(application, "foreground", android(drawable="@drawable/ic_application_foreground"))
    return {"drawable/ic_launcher_foreground.xml": drawn(1), "mipmap-anydpi-v26/ic_launcher.xml": launcher,
            "drawable/ic_application_background.xml": ground, "drawable/ic_application_foreground.xml": drawn(SHARE),
            "mipmap-anydpi-v26/ic_application.xml": application}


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
