"""Every query of the type classes against the official BWAPILIB sources built into a small program."""
from __future__ import annotations

import subprocess

import pytest

from bwrapi_bwapi import types as bw
from upstream_root import SOURCE, cpp_compiler, requires_upstream

_SOURCES = ("UnitType", "TechType", "UpgradeType", "WeaponType", "Race", "Order", "DamageType", "ExplosionType",
            "UnitSizeType", "BulletType", "PlayerType", "GameType", "UnitCommandType", "Error", "Color")
_LEVELS = range(0, 6)

# (cpp class, python class, [(method, kind)]); kinds: int bool double type pair map set tile
_QUERIES = (
    ("UnitType", bw.UnitType, [
        ("getRace", "type"), ("whatBuilds", "pair"), ("requiredUnits", "map"), ("requiredTech", "type"),
        ("cloakingTech", "type"), ("abilities", "set"), ("upgrades", "set"), ("armorUpgrade", "type"),
        ("maxHitPoints", "int"), ("maxShields", "int"), ("maxEnergy", "int"), ("armor", "int"),
        ("mineralPrice", "int"), ("gasPrice", "int"), ("buildTime", "int"), ("supplyRequired", "int"),
        ("supplyProvided", "int"), ("spaceRequired", "int"), ("spaceProvided", "int"), ("buildScore", "int"),
        ("destroyScore", "int"), ("size", "type"), ("tileWidth", "int"), ("tileHeight", "int"),
        ("tileSize", "tile"), ("dimensionLeft", "int"), ("dimensionUp", "int"), ("dimensionRight", "int"),
        ("dimensionDown", "int"), ("width", "int"), ("height", "int"), ("seekRange", "int"),
        ("sightRange", "int"), ("groundWeapon", "type"), ("maxGroundHits", "int"), ("airWeapon", "type"),
        ("maxAirHits", "int"), ("topSpeed", "double"), ("acceleration", "int"), ("haltDistance", "int"),
        ("turnRadius", "int"), ("canProduce", "bool"), ("canAttack", "bool"), ("canMove", "bool"),
        ("isFlyer", "bool"), ("regeneratesHP", "bool"), ("isSpellcaster", "bool"), ("hasPermanentCloak", "bool"),
        ("isInvincible", "bool"), ("isOrganic", "bool"), ("isMechanical", "bool"), ("isRobotic", "bool"),
        ("isDetector", "bool"), ("isResourceContainer", "bool"), ("isResourceDepot", "bool"),
        ("isRefinery", "bool"), ("isWorker", "bool"), ("requiresPsi", "bool"), ("requiresCreep", "bool"),
        ("isTwoUnitsInOneEgg", "bool"), ("isBurrowable", "bool"), ("isCloakable", "bool"), ("isBuilding", "bool"),
        ("isAddon", "bool"), ("isFlyingBuilding", "bool"), ("isNeutral", "bool"), ("isHero", "bool"),
        ("isPowerup", "bool"), ("isBeacon", "bool"), ("isFlagBeacon", "bool"), ("isSpecialBuilding", "bool"),
        ("isSpell", "bool"), ("producesCreep", "bool"), ("producesLarva", "bool"), ("isMineralField", "bool"),
        ("isCritter", "bool"), ("canBuildAddon", "bool"), ("buildsWhat", "set"), ("researchesWhat", "set"),
        ("upgradesWhat", "set"), ("isSuccessorOf", "successor"),
    ]),
    ("TechType", bw.TechType, [
        ("getRace", "type"), ("mineralPrice", "int"), ("gasPrice", "int"), ("researchTime", "int"),
        ("energyCost", "int"), ("whatResearches", "type"), ("getWeapon", "type"), ("targetsUnit", "bool"),
        ("targetsPosition", "bool"), ("whatUses", "set"), ("getOrder", "type"), ("requiredUnit", "type"),
    ]),
    ("UpgradeType", bw.UpgradeType, [
        ("getRace", "type"), ("mineralPriceFactor", "int"), ("gasPriceFactor", "int"), ("upgradeTimeFactor", "int"),
        ("maxRepeats", "int"), ("whatUpgrades", "type"), ("whatUses", "set"),
        ("mineralPrice", "level"), ("gasPrice", "level"), ("upgradeTime", "level"), ("whatsRequired", "leveltype"),
    ]),
    ("WeaponType", bw.WeaponType, [
        ("getTech", "type"), ("whatUses", "type"), ("damageAmount", "int"), ("damageBonus", "int"),
        ("damageCooldown", "int"), ("damageFactor", "int"), ("upgradeType", "type"), ("damageType", "type"),
        ("explosionType", "type"), ("minRange", "int"), ("maxRange", "int"), ("innerSplashRadius", "int"),
        ("medianSplashRadius", "int"), ("outerSplashRadius", "int"), ("targetsAir", "bool"),
        ("targetsGround", "bool"), ("targetsMechanical", "bool"), ("targetsOrganic", "bool"),
        ("targetsNonBuilding", "bool"), ("targetsNonRobotic", "bool"), ("targetsTerrain", "bool"),
        ("targetsOrgOrMech", "bool"), ("targetsOwn", "bool"),
    ]),
    ("Race", bw.Race, [
        ("getWorker", "type"), ("getResourceDepot", "type"), ("getCenter", "type"), ("getRefinery", "type"),
        ("getTransport", "type"), ("getSupplyProvider", "type"),
    ]),
    ("PlayerType", bw.PlayerType, [("isLobbyType", "bool"), ("isGameType", "bool")]),
    ("Color", bw.Color, [("red", "int"), ("green", "int"), ("blue", "int")]),
    ("Order", bw.Order, []),
    ("DamageType", bw.DamageType, []),
    ("ExplosionType", bw.ExplosionType, []),
    ("UnitSizeType", bw.UnitSizeType, []),
    ("BulletType", bw.BulletType, []),
    ("GameType", bw.GameType, []),
    ("UnitCommandType", bw.UnitCommandType, []),
    ("Error", bw.Error, []),
)
_STATIC_SETS = (
    ("UnitTypes", "allUnitTypes", bw.UnitTypes), ("UnitTypes", "allMacroTypes", bw.UnitTypes),
    ("TechTypes", "allTechTypes", bw.TechTypes), ("UpgradeTypes", "allUpgradeTypes", bw.UpgradeTypes),
    ("WeaponTypes", "allWeaponTypes", bw.WeaponTypes), ("WeaponTypes", "normalWeaponTypes", bw.WeaponTypes),
    ("WeaponTypes", "specialWeaponTypes", bw.WeaponTypes), ("Races", "allRaces", bw.Races),
    ("PlayerTypes", "allPlayerTypes", bw.PlayerTypes), ("GameTypes", "allGameTypes", bw.GameTypes),
    ("DamageTypes", "allDamageTypes", bw.DamageTypes), ("ExplosionTypes", "allExplosionTypes", bw.ExplosionTypes),
    ("UnitSizeTypes", "allUnitSizeTypes", bw.UnitSizeTypes), ("BulletTypes", "allBulletTypes", bw.BulletTypes),
    ("Errors", "allErrors", bw.Errors), ("Orders", "allOrders", bw.Orders),
    ("UnitCommandTypes", "allUnitCommandTypes", bw.UnitCommandTypes),
)
_NAME_PROBES = ("{}", "{lower}", "{spaced}", "{upper}")


def _count(python_class) -> int:
    return int(python_class.getType("no such type")) + 1


def _cpp_value(kind: str, call: str) -> str:
    if kind in ("int", "bool", "type"):
        return f'std::printf("%d", (int)({call}));'
    if kind == "double":
        return f'std::printf("%.17g", (double)({call}));'
    if kind == "pair":
        return f'{{ auto p = {call}; std::printf("%d,%d", (int)p.first, p.second); }}'
    if kind == "tile":
        return f'{{ auto p = {call}; std::printf("%d,%d", p.x, p.y); }}'
    if kind == "map":
        return f'{{ std::map<int,int> m; for (auto &e : {call}) m[(int)e.first] = e.second; for (auto &e : m) std::printf("%d:%d ", e.first, e.second); }}'
    if kind == "set":
        return f'{{ std::set<int> s; for (auto &e : {call}) s.insert((int)e); for (int e : s) std::printf("%d ", e); }}'
    raise AssertionError(kind)


def _driver() -> str:
    lines = [
        "#include <BWAPI.h>", "#include <cstdio>", "#include <map>", "#include <set>", "#include <string>",
        "#include <cctype>", "using namespace BWAPI;",
        "static std::string variant(const std::string &name, int mode) {",
        "  std::string s = name;",
        "  for (char &c : s) { if (mode == 1) c = (char)std::tolower((unsigned char)c);",
        "    if (mode == 2) c = c == '_' ? ' ' : c; if (mode == 3) c = (char)std::toupper((unsigned char)c); }",
        "  return s; }",
        "int main() {",
    ]
    for cpp, python_class, queries in _QUERIES:
        count = _count(python_class)
        lines.append(f"  for (int i = 0; i < {count}; ++i) {{ {cpp} t(i);")
        lines.append(f'    std::printf("{cpp} %d name %s\\n", i, t.getName().c_str());')
        lines.append(f'    std::printf("{cpp} %d valid %d\\n", i, (int)t.isValid());')
        for mode in range(4):
            lines.append(f'    std::printf("{cpp} %d lookup{mode} %d\\n", i, (int){cpp}::getType(variant(t.getName(), {mode})));')
        for method, kind in queries:
            if kind == "successor":
                lines.append(f'    std::printf("{cpp} %d {method} ", i); for (int j = 0; j < {count}; ++j) '
                             f"if (t.{method}({cpp}(j))) std::printf(\"%d \", j); std::printf(\"\\n\");")
            elif kind in ("level", "leveltype"):
                lines.append(f'    std::printf("{cpp} %d {method} ", i); for (int l : {{0,1,2,3,4,5}}) {{ '
                             f'std::printf("%d ", (int)t.{method}(l)); }} std::printf("\\n");')
            else:
                lines.append(f'    std::printf("{cpp} %d {method} ", i); {_cpp_value(kind, f"t.{method}()")} std::printf("\\n");')
        lines.append("  }")
    for namespace, method, _ in _STATIC_SETS:
        lines.append(f'  {{ std::set<int> s; for (auto &e : {namespace}::{method}()) s.insert((int)e); '
                     f'std::printf("{namespace}.{method} "); for (int e : s) std::printf("%d ", e); std::printf("\\n"); }}')
    lines.append('  std::printf("UnitTypes.maxUnitWidth %d\\n", UnitTypes::maxUnitWidth());')
    lines.append('  std::printf("UnitTypes.maxUnitHeight %d\\n", UnitTypes::maxUnitHeight());')
    lines.append("}")
    return "\n".join(lines)


def _python_value(kind: str, value) -> str:
    if kind in ("int", "bool", "type"):
        return str(int(value))
    if kind == "double":
        return f"{float(value):.17g}"
    if kind == "pair":
        return f"{int(value[0])},{value[1]}"
    if kind == "tile":
        return f"{value.x},{value.y}"
    if kind == "map":
        return "".join(f"{key}:{count} " for key, count in sorted((int(k), v) for k, v in value.items()))
    return "".join(f"{key} " for key in sorted(int(item) for item in value))


def _python_lines() -> list[str]:
    lines = []
    for cpp, python_class, queries in _QUERIES:
        count = _count(python_class)
        for i in range(count):
            t = python_class(i)
            lines.append(f"{cpp} {i} name {t.getName()}")
            lines.append(f"{cpp} {i} valid {int(t.isValid())}")
            for mode in range(4):
                name = t.getName()
                variant = (name, name.lower(), name.replace("_", " "), name.upper())[mode]
                lines.append(f"{cpp} {i} lookup{mode} {int(python_class.getType(variant))}")
            for method, kind in queries:
                call = getattr(t, method)
                if kind == "successor":
                    text = "".join(f"{j} " for j in range(count) if call(python_class(j)))
                elif kind == "level":
                    text = "".join(f"{call(level)} " for level in _LEVELS)
                elif kind == "leveltype":
                    text = "".join(f"{int(call(level))} " for level in _LEVELS)
                else:
                    text = _python_value(kind, call())
                lines.append(f"{cpp} {i} {method} {text}")
    for namespace, method, holder in _STATIC_SETS:
        lines.append(f"{namespace}.{method} " + "".join(f"{key} " for key in sorted(int(x) for x in getattr(holder, method)())))
    lines.append(f"UnitTypes.maxUnitWidth {bw.UnitTypes.maxUnitWidth()}")
    lines.append(f"UnitTypes.maxUnitHeight {bw.UnitTypes.maxUnitHeight()}")
    return lines


@pytest.fixture(scope="module")
def official_lines(tmp_path_factory):
    folder = tmp_path_factory.mktemp("type_methods")
    source = folder / "queries.cpp"
    source.write_text(_driver(), encoding="utf-8")
    library = SOURCE / "BWAPILIB" / "Source"
    binary = folder / "queries"
    subprocess.run(
        [cpp_compiler(), "-std=c++17", "-w", f"-I{SOURCE / 'include'}", f"-I{SOURCE / 'BWAPILIB'}", str(source),
         *(str(library / f"{name}.cpp") for name in _SOURCES), "-o", str(binary)],
        check=True, capture_output=True, text=True)
    return subprocess.run([str(binary)], check=True, capture_output=True, text=True).stdout.splitlines()


@requires_upstream
def test_every_type_query_matches_the_official_sources(official_lines):
    official = [line.rstrip() for line in official_lines]
    python = [line.rstrip() for line in _python_lines()]
    assert len(python) == len(official)
    mismatches = [f"python {mine!r} official {theirs!r}" for mine, theirs in zip(python, official) if mine != theirs]
    assert not mismatches, "\n".join(mismatches[:40])
