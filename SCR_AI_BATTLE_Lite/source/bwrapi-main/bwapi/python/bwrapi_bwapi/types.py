# SPDX-License-Identifier: LGPL-3.0-only
"""BWAPI type classes (UnitType, TechType, UpgradeType, WeaponType, Race ...) and their constant namespaces: an int ID with data lookup methods."""

from __future__ import annotations

from operator import index
from collections import deque
from types import SimpleNamespace
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from typing import Self

from .position import TilePosition

from ._type_data import TYPE_DATA
from .containers import SetContainer

_IDS_BY_NAME: dict[str, dict[str, int]] = {}
_NONE_IDS: dict[type, int] = {}
_INSTANCES: dict[type, list] = {}


def _normalize(name: str) -> str:
    return "".join(c.lower() for c in name if c != "_" and not c.isspace())


class Type(int):
    """Base of the BWAPI type values (UnitType, TechType, ...): an int ID with helper methods. One shared instance
    exists per ID, so the constants can be compared with ==."""

    set = SetContainer
    list = deque

    def __new__(cls, value=None) -> Self:
        instances = _INSTANCES.get(cls)
        if instances is None:
            enum = TYPE_DATA[cls.__name__]["enum"]
            _NONE_IDS[cls] = enum["None"]
            instances = _INSTANCES[cls] = [None] * (enum["Unknown"] + 1)
        value = _NONE_IDS[cls] if value is None else index(value)
        if not 0 <= value < len(instances):
            value = len(instances) - 1
        instance = instances[value]
        if instance is None:
            instance = instances[value] = int.__new__(cls, value)
        return instance

    def getID(self) -> int:
        """ID of the type."""
        return int(self)

    def isValid(self) -> bool:
        """True when the ID is a defined value of the type (up to and including Unknown)."""
        return 0 <= self <= TYPE_DATA[type(self).__name__]["enum"]["Unknown"]

    def getName(self) -> str:
        """Name of the type, for example "Terran_Marine"."""
        return TYPE_DATA[type(self).__name__]["names"][self]

    def toString(self) -> str:
        """Same as getName."""
        return self.getName()

    def c_str(self) -> str:
        """Same as getName."""
        return self.getName()

    def __str__(self) -> str:
        return self.getName()

    def __repr__(self) -> str:
        cls = type(self)
        name = _REPR_NAMES.get(cls, {}).get(int(self))
        return f"{cls.__name__}s.{name}" if name else f"{cls.__name__}({int(self)})"

    @classmethod
    def getType(cls, name: str) -> Self:
        """Type with the given name, ignoring case, underscores and spaces; the Unknown value when no type has that
        name."""
        ids = _IDS_BY_NAME.get(cls.__name__)
        if ids is None:
            ids = _IDS_BY_NAME[cls.__name__] = {}
            for type_id, candidate in enumerate(TYPE_DATA[cls.__name__]["names"]):
                ids.setdefault(_normalize(candidate), type_id)
        type_id = ids.get(_normalize(name))
        return cls(TYPE_DATA[cls.__name__]["enum"]["Unknown"] if type_id is None else type_id)


class UnitType(Type):
    """Kind of unit, building or resource. The constants live in UnitTypes, for example UnitTypes.Terran_Marine."""

    def getRace(self) -> Race:
        """Race of the unit type."""
        return Race(self._t_unitRace[self])

    def whatBuilds(self) -> tuple[UnitType, int]:
        """Pair (type that produces this one, number of them needed): the count is 0 when nothing produces it, 2
        for Archons and 1 otherwise."""
        builder = UnitType(self._t_whatBuilds[self])
        return builder, 0 if builder == _NO_UNIT else 2 if self in _ARCHON_TYPES else 1

    def requiredUnits(self) -> dict[UnitType, int]:
        """Unit types that must exist to produce this type (including its builder), mapped to the amount needed."""
        result = {}
        if self in TYPE_DATA["UnitType"]["unitTypeSet"]:
            builder, count = self.whatBuilds()
            if builder != _NO_UNIT:
                result[builder] = count
        for unit, required, count in TYPE_DATA["UnitType"]["requirements"]:
            if unit == self:
                result[UnitType(required)] = count
        return result

    def requiredTech(self) -> TechType:
        """Tech needed to produce this type (Lurker Aspect for Lurkers); TechTypes.None_ otherwise."""
        return TechTypes.Lurker_Aspect if self in _LURKER_TYPES else _NO_TECH

    def cloakingTech(self) -> TechType:
        """Tech that lets this unit cloak; TechTypes.None_ for units that cannot."""
        return (TechTypes.Personnel_Cloaking if self in _PERSONNEL_CLOAKERS
                else TechTypes.Cloaking_Field if self in _FIELD_CLOAKERS else _NO_TECH)

    def abilities(self) -> SetContainer[TechType]:
        """Tech types the unit can use."""
        return SetContainer(TechType(x) for x in self._t_unitTechs[self])

    def upgrades(self) -> SetContainer[UpgradeType]:
        """Upgrade types that improve the unit."""
        return SetContainer(UpgradeType(x) for x in self._t_upgrades[self])

    def armorUpgrade(self) -> UpgradeType:
        """Upgrade type that raises the unit's armor."""
        return UpgradeType(self._t_armorUpgrade[self])

    def maxHitPoints(self) -> int:
        """Maximum hit points."""
        return self._t_defaultMaxHP[self]

    def maxShields(self) -> int:
        """Maximum shield points."""
        return self._t_defaultMaxSP[self]

    def maxEnergy(self) -> int:
        """Maximum energy without upgrades; 0 for units that are not spellcasters."""
        return (250 if self.isHero() else 200) if self.isSpellcaster() else 0

    def armor(self) -> int:
        """Base armor without upgrades."""
        return self._t_defaultArmorAmount[self]

    def mineralPrice(self) -> int:
        """Mineral cost."""
        return self._t_defaultOreCost[self]

    def gasPrice(self) -> int:
        """Gas cost."""
        return self._t_defaultGasCost[self]

    def buildTime(self) -> int:
        """Build time in frames."""
        return self._t_defaultTimeCost[self]

    def supplyRequired(self) -> int:
        """Supply the unit needs, in half-supply units (2 per displayed supply)."""
        return self._t_unitSupplyRequired[self]

    def supplyProvided(self) -> int:
        """Supply the unit provides, in half-supply units (2 per displayed supply)."""
        return self._t_unitSupplyProvided[self]

    def spaceRequired(self) -> int:
        """Transport space the unit takes up."""
        return self._t_unitSpaceRequired[self]

    def spaceProvided(self) -> int:
        """Transport space the unit provides."""
        return self._t_unitSpaceProvided[self]

    def buildScore(self) -> int:
        """Points added to the building or unit score when one is built."""
        return self._t_unitBuildScore[self]

    def destroyScore(self) -> int:
        """Points added to the razing or kill score when one is destroyed."""
        return self._t_unitDestroyScore[self]

    def size(self) -> UnitSizeType:
        """Size class of the unit (small, medium, large, independent)."""
        return UnitSizeType(self._t_unitSize[self])

    def tileWidth(self) -> int:
        """Width of the footprint in build tiles."""
        return self._t_unitDimensions[self][0]

    def tileHeight(self) -> int:
        """Height of the footprint in build tiles."""
        return self._t_unitDimensions[self][1]

    def tileSize(self) -> TilePosition:
        """Footprint in build tiles."""
        return TilePosition(self.tileWidth(), self.tileHeight())

    def dimensionLeft(self) -> int:
        """Pixels from the unit's center to the left edge of its bounding box."""
        return self._t_unitDimensions[self][2]

    def dimensionUp(self) -> int:
        """Pixels from the unit's center to the top edge of its bounding box."""
        return self._t_unitDimensions[self][3]

    def dimensionRight(self) -> int:
        """Pixels from the unit's center to the right edge of its bounding box."""
        return self._t_unitDimensions[self][4]

    def dimensionDown(self) -> int:
        """Pixels from the unit's center to the bottom edge of its bounding box."""
        return self._t_unitDimensions[self][5]

    def width(self) -> int:
        """Width of the bounding box in pixels."""
        return self.dimensionLeft() + 1 + self.dimensionRight()

    def height(self) -> int:
        """Height of the bounding box in pixels."""
        return self.dimensionUp() + 1 + self.dimensionDown()

    def seekRange(self) -> int:
        """Range in pixels within which the unit looks for targets."""
        return self._t_seekRangeTiles[self] * 32

    def sightRange(self) -> int:
        """Sight range in pixels, without upgrades."""
        return self._t_sightRangeTiles[self] * 32

    def groundWeapon(self) -> WeaponType:
        """Weapon used against ground units; WeaponTypes.None_ when it has none."""
        return WeaponType(self._t_groundWeapon[self])

    def airWeapon(self) -> WeaponType:
        """Weapon used against air units; WeaponTypes.None_ when it has none."""
        return WeaponType(self._t_airWeapon[self])

    def maxGroundHits(self) -> int:
        """Number of hits of one ground attack."""
        return self._t_groundWeaponHits[self]

    def maxAirHits(self) -> int:
        """Number of hits of one air attack."""
        return self._t_airWeaponHits[self]

    def topSpeed(self) -> float:
        """Top speed in pixels per frame, without upgrades."""
        return self._t_unitTopSpeeds[self]

    def acceleration(self) -> int:
        """Acceleration in the game's internal units."""
        return self._t_unitAcceleration[self]

    def haltDistance(self) -> int:
        """Distance the unit needs to stop, in the game's internal units."""
        return self._t_unitHaltDistance[self]

    def turnRadius(self) -> int:
        """Turn radius of the unit in the game's internal units."""
        return self._t_unitTurnRadius[self]

    def _flag(self, name) -> bool: return bool(self._t_unitFlags[self] & TYPE_DATA["UnitType"]["flagBits"][name])

    def canProduce(self) -> bool:
        """True when the unit can produce other units."""
        return self._flag("ProducesUnits")

    def canAttack(self) -> bool:
        """True when the unit can attack."""
        if self in _AMMO_ATTACKERS: return True
        if self == UnitTypes.Special_Independant_Starport: return False
        return self.airWeapon() != _NO_WEAPON or self.groundWeapon() != _NO_WEAPON

    def canMove(self) -> bool:
        """True when the unit can move."""
        return self._flag("AutoAttackAndMove")

    def isFlyer(self) -> bool:
        """True for flying units."""
        return self._flag("Flyer")

    def regeneratesHP(self) -> bool:
        """True when the unit regenerates hit points."""
        return self._flag("RegeneratesHP")

    def isSpellcaster(self) -> bool:
        """True for units that use energy abilities."""
        return self._flag("Spellcaster")

    def hasPermanentCloak(self) -> bool:
        """True when the unit is always cloaked."""
        return self._flag("PermanentCloak")

    def isInvincible(self) -> bool:
        """True when the unit cannot be damaged."""
        return self._flag("Invincible")

    def isOrganic(self) -> bool:
        """True for organic units."""
        return self._flag("OrganicUnit")

    def isMechanical(self) -> bool:
        """True for mechanical units."""
        return self._flag("Mechanical")

    def isRobotic(self) -> bool:
        """True for robotic units."""
        return self._flag("RoboticUnit")

    def isDetector(self) -> bool:
        """True for units and buildings that detect cloaked units."""
        return self._flag("Detector")

    def isResourceContainer(self) -> bool:
        """True for mineral fields, geysers and refineries."""
        return self._flag("ResourceContainer")

    def isResourceDepot(self) -> bool:
        """True for buildings that workers return resources to."""
        return self._flag("ResourceDepot")

    def isRefinery(self) -> bool:
        """True for Refinery, Extractor and Assimilator."""
        return self in _REFINERIES

    def isWorker(self) -> bool:
        """True for workers."""
        return self._flag("Worker")

    def requiresPsi(self) -> bool:
        """True when the unit needs pylon power."""
        return self._flag("RequiresPsi")

    def requiresCreep(self) -> bool:
        """True when the building needs creep to be placed."""
        return self._flag("CreepBuilding")

    def isTwoUnitsInOneEgg(self) -> bool:
        """True when one egg hatches two of this unit."""
        return self._flag("TwoUnitsIn1Egg")

    def isBurrowable(self) -> bool:
        """True when the unit can burrow."""
        return self._flag("Burrowable")

    def isCloakable(self) -> bool:
        """True when the unit can cloak."""
        return self._flag("Cloakable")

    def isBuilding(self) -> bool:
        """True for buildings."""
        return self._flag("Building")

    def isAddon(self) -> bool:
        """True for Terran addons."""
        return self._flag("Addon")

    def isFlyingBuilding(self) -> bool:
        """True for Terran buildings that can lift off."""
        return self._flag("FlyingBuilding")

    def isNeutral(self) -> bool:
        """True for neutral objects: critters, resources and spell effects."""
        return self.getRace() == _NO_RACE and (self.isCritter() or self.isResourceContainer() or self.isSpell())

    def isHero(self) -> bool:
        """True for hero units, including the Dark Templar hero and the Civilian."""
        return self._flag("Hero") or self in _EXTRA_HEROES

    def isPowerup(self) -> bool:
        """True for powerups such as flags and crystals."""
        return self in _CRYSTALS or UnitTypes.Powerup_Flag <= self < _NO_UNIT

    def isBeacon(self) -> bool:
        """True for the Zerg, Terran and Protoss beacons."""
        return self in _BEACONS

    def isFlagBeacon(self) -> bool:
        """True for the Zerg, Terran and Protoss flag beacons."""
        return self in _FLAG_BEACONS

    def isSpecialBuilding(self) -> bool:
        """True for buildings that no unit builds, except the Infested Command Center."""
        return self.isBuilding() and self.whatBuilds()[1] == 0 and self != UnitTypes.Zerg_Infested_Command_Center

    def isSpell(self) -> bool:
        """True for spell effects: Dark Swarm, Disruption Web and Scanner Sweep."""
        return self in _SPELLS

    def producesCreep(self) -> bool:
        """True for buildings that spread creep: larva producers and the creep colonies."""
        return self.producesLarva() or self in _CREEP_COLONIES

    def producesLarva(self) -> bool:
        """True for Hatchery, Lair and Hive."""
        return self in _LARVA_PRODUCERS

    def isMineralField(self) -> bool:
        """True for the three mineral field types."""
        return self in _MINERAL_FIELDS

    def isCritter(self) -> bool:
        """True for the critter types."""
        return self in _CRITTERS

    def canBuildAddon(self) -> bool:
        """True for the Terran buildings that can build an addon."""
        return self in _ADDON_BUILDERS

    def buildsWhat(self) -> SetContainer[UnitType]:
        """Unit types this type builds, trains or morphs into."""
        return SetContainer(UnitType(x) for x in self._t_buildsWhat[self])

    def researchesWhat(self) -> SetContainer[TechType]:
        """Tech types this building researches."""
        return SetContainer(TechType(x) for x in self._t_researchesWhat[self])

    def upgradesWhat(self) -> SetContainer[UpgradeType]:
        """Upgrade types this building researches."""
        return SetContainer(UpgradeType(x) for x in self._t_upgradesWhat[self])

    def isSuccessorOf(self, type: UnitType) -> bool:
        """True when this type is `type` or a later stage of it (Lair or Hive for Hatchery, Hive for Lair,
        Greater Spire for Spire)."""
        return (self == type
                or (type == UnitTypes.Zerg_Hatchery and self in (UnitTypes.Zerg_Lair, UnitTypes.Zerg_Hive))
                or (type == UnitTypes.Zerg_Lair and self == UnitTypes.Zerg_Hive)
                or (type == UnitTypes.Zerg_Spire and self == UnitTypes.Zerg_Greater_Spire))


class TechType(Type):
    """Kind of tech ability or research. The constants live in TechTypes, for example TechTypes.Stim_Packs."""

    def getRace(self) -> Race:
        """Race that uses the tech."""
        return Race(self._t_techRaces[self])

    def mineralPrice(self) -> int:
        """Mineral cost."""
        return self._t_defaultOreCost[self]

    def gasPrice(self) -> int:
        """Gas cost (the same as the mineral cost)."""
        return self.mineralPrice()

    def researchTime(self) -> int:
        """Research time in frames."""
        return self._t_defaultTimeCost[self]

    def energyCost(self) -> int:
        """Energy cost of one use."""
        return self._t_defaultEnergyCost[self]

    def whatResearches(self) -> UnitType:
        """Unit type that researches the tech."""
        return UnitType(self._t_whatResearches[self])

    def getWeapon(self) -> WeaponType:
        """Weapon type the tech uses."""
        return WeaponType(self._t_techWeapons[self])

    def targetsUnit(self) -> bool:
        """True when the tech is used on a unit."""
        return bool(self._t_techTypeFlags[self] & _TARGETS_UNIT)

    def targetsPosition(self) -> bool:
        """True when the tech is used on a position."""
        return bool(self._t_techTypeFlags[self] & _TARGETS_POSITION)

    def whatUses(self) -> SetContainer[UnitType]:
        """Unit types that can use the tech."""
        return SetContainer(UnitType(x) for x in self._t_techWhatUses[self])

    def getOrder(self) -> Order:
        """Order the game uses when the tech is cast."""
        return Order(self._t_techOrders[self])

    def requiredUnit(self) -> UnitType:
        """Unit type that must exist to research the tech; UnitTypes.None_ when none."""
        return UnitTypes.Zerg_Lair if self == TechTypes.Lurker_Aspect else _NO_UNIT


class UpgradeType(Type):
    """Kind of upgrade. The constants live in UpgradeTypes, for example UpgradeTypes.Terran_Infantry_Armor."""

    def getRace(self) -> Race:
        """Race that uses the upgrade."""
        return Race(self._t_upgradeRaces[self])

    def mineralPrice(self, level: int = 1) -> int:
        """Mineral cost of the given level (default 1)."""
        return self._t_defaultOreCostBase[self] + max(0, index(level) - 1) * self.mineralPriceFactor()

    def mineralPriceFactor(self) -> int:
        """Mineral cost added for each level after the first."""
        return self._t_defaultOreCostFactor[self]

    def gasPrice(self, level: int = 1) -> int:
        """Gas cost of the given level (default 1)."""
        return self.mineralPrice(level)

    def gasPriceFactor(self) -> int:
        """Gas cost added for each level after the first."""
        return self.mineralPriceFactor()

    def upgradeTime(self, level: int = 1) -> int:
        """Research time in frames of the given level (default 1)."""
        return self._t_defaultTimeCostBase[self] + max(0, index(level) - 1) * self.upgradeTimeFactor()

    def upgradeTimeFactor(self) -> int:
        """Research time added for each level after the first, in frames."""
        return self._t_defaultTimeCostFactor[self]

    def whatUpgrades(self) -> UnitType:
        """Unit type that researches the upgrade."""
        return UnitType(self._t_whatUpgrades[self])

    def whatUses(self) -> SetContainer[UnitType]:
        """Unit types the upgrade improves."""
        return SetContainer(UnitType(x) for x in self._t_upgradeWhatUses[self])

    def maxRepeats(self) -> int:
        """Maximum level of the upgrade."""
        return self._t_defaultMaxRepeats[self]

    def whatsRequired(self, level: int = 1) -> UnitType:
        """Unit type that must exist to research the given level (default 1); UnitTypes.None_ when none."""
        level = index(level)
        return UnitType(TYPE_DATA["UpgradeType"]["requirements"][level - 1][self] if 1 <= level <= 3 else _NO_UNIT)


class WeaponType(Type):
    """Kind of weapon. The constants live in WeaponTypes, for example WeaponTypes.Gauss_Rifle."""

    def getTech(self) -> TechType:
        """Tech type the weapon belongs to."""
        return TechType(self._t_attachedTech[self])

    def whatUses(self) -> UnitType:
        """Unit type that uses the weapon."""
        return UnitType(self._t_whatUses[self])

    def damageAmount(self) -> int:
        """Base damage of one hit, without upgrades."""
        return self._t_defaultWpnDamageAmt[self]

    def damageBonus(self) -> int:
        """Damage added per upgrade level."""
        return self._t_defaultWpnDamageBonus[self]

    def damageCooldown(self) -> int:
        """Frames between attacks."""
        return self._t_wpnDamageCooldowns[self]

    def damageFactor(self) -> int:
        """Multiplier applied to the damage of one attack (the number of hits)."""
        return self._t_wpnDamageFactor[self]

    def upgradeType(self) -> UpgradeType:
        """Upgrade type that increases the weapon's damage."""
        return UpgradeType(self._t_upgrade[self])

    def damageType(self) -> DamageType:
        """Damage type of the weapon (normal, concussive, explosive, ...)."""
        return DamageType(self._t_damageType[self])

    def explosionType(self) -> ExplosionType:
        """Explosion type of the weapon."""
        return ExplosionType(self._t_explosionType[self])

    def minRange(self) -> int:
        """Minimum range in pixels; 0 when there is none."""
        return self._t_wpnMinRange[self]

    def maxRange(self) -> int:
        """Maximum range in pixels, without upgrades."""
        return self._t_wpnMaxRange[self]

    def innerSplashRadius(self) -> int:
        """Radius in pixels of the full-damage splash area."""
        return self._t_wpnSplashRangeInner[self]

    def medianSplashRadius(self) -> int:
        """Radius in pixels of the half-damage splash area."""
        return self._t_wpnSplashRangeMid[self]

    def outerSplashRadius(self) -> int:
        """Radius in pixels of the quarter-damage splash area."""
        return self._t_wpnSplashRangeOuter[self]

    def _flag(self, name) -> bool: return bool(self._t_wpnFlags[self] & TYPE_DATA["WeaponType"]["flagBits"][name])

    def targetsAir(self) -> bool:
        """True when the weapon can hit air units."""
        return self._flag("TARG_AIR")

    def targetsGround(self) -> bool:
        """True when the weapon can hit ground units."""
        return self._flag("TARG_GROUND")

    def targetsMechanical(self) -> bool:
        """True when the weapon's data marks it as targeting mechanical units only."""
        return self._flag("TARG_MECH")

    def targetsOrganic(self) -> bool:
        """True when the weapon's data marks it as targeting organic units only."""
        return self._flag("TARG_ORGANIC")

    def targetsNonBuilding(self) -> bool:
        """True when the weapon's data marks it as unable to target buildings."""
        return self._flag("TARG_NOBUILD")

    def targetsNonRobotic(self) -> bool:
        """True when the weapon's data marks it as unable to target robotic units."""
        return self._flag("TARG_NOROBOT")

    def targetsTerrain(self) -> bool:
        """True when the weapon can target terrain."""
        return self._flag("TARG_TERRAIN")

    def targetsOrgOrMech(self) -> bool:
        """True when the weapon's data marks it as targeting organic or mechanical units only."""
        return self._flag("TARG_ORGMECH")

    def targetsOwn(self) -> bool:
        """True when the weapon's data marks it as targeting the owner's own units only."""
        return self._flag("TARG_OWN")


class Race(Type):
    """Kind of race. The constants live in Races, for example Races.Terran."""

    def getWorker(self) -> UnitType:
        """Worker unit type of the race."""
        return UnitType(self._t_workerTypes[self])

    def getResourceDepot(self) -> UnitType:
        """Main base unit type of the race."""
        return UnitType(self._t_baseTypes[self])

    def getCenter(self) -> UnitType:
        """Same as getResourceDepot."""
        return self.getResourceDepot()

    def getRefinery(self) -> UnitType:
        """Refinery unit type of the race."""
        return UnitType(self._t_refineryTypes[self])

    def getTransport(self) -> UnitType:
        """Transport unit type of the race."""
        return UnitType(self._t_transportTypes[self])

    def getSupplyProvider(self) -> UnitType:
        """Supply provider unit type of the race."""
        return UnitType(self._t_supplyTypes[self])


class PlayerType(Type):
    """Kind of player slot. The constants live in PlayerTypes, for example PlayerTypes.Computer."""

    def isLobbyType(self) -> bool:
        """True for the types a lobby slot can have."""
        return self in _LOBBY_PLAYER_TYPES

    def isGameType(self) -> bool:
        """True for the types a player in a running game can have."""
        return self in _GAME_PLAYER_TYPES


class GameType(Type):
    """Kind of game. The constants live in GameTypes, for example GameTypes.Melee."""


class DamageType(Type):
    """Kind of damage. The constants live in DamageTypes, for example DamageTypes.Explosive."""


class ExplosionType(Type):
    """Kind of explosion. The constants live in ExplosionTypes."""


class UnitSizeType(Type):
    """Size class of a unit. The constants live in UnitSizeTypes, for example UnitSizeTypes.Large."""


class BulletType(Type):
    """Kind of bullet. The constants live in BulletTypes."""


class Error(Type):
    """Result code of an API call. The constants live in Errors, for example Errors.Insufficient_Minerals."""


class Order(Type):
    """Kind of unit order. The constants live in Orders, for example Orders.Move."""


class UnitCommandType(Type):
    """Kind of unit command. The constants live in UnitCommandTypes, for example UnitCommandTypes.Attack_Unit."""


class Color(Type):
    """A palette color of the game. Construct it from a palette index, or from red, green and blue values (0-255)
    to get the closest palette color; the constants live in Colors."""

    def __new__(cls, red=0, green=None, blue=None) -> Self:
        if green is None and blue is None:
            return super().__new__(cls, red)
        if green is None or blue is None:
            raise TypeError("Color needs all three RGB components")
        rgb = tuple(index(value) & 252 for value in (red, green, blue))
        palette = TYPE_DATA["Color"]["palette"]
        # getRGBIndex: BYTE conversion, 6-bit quantization, reserved colors and 255 skipped, first tie wins.
        best = min((i for i in range(255) if len(palette[i]) == 3 or palette[i][3] == 0),
                   key=lambda i: sum((rgb[c] - palette[i][c]) ** 2 for c in range(3)))
        return super().__new__(cls, best)

    def red(self) -> int:
        """Red component of the color, 0-255."""
        return self._t_palette[self][0]

    def green(self) -> int:
        """Green component of the color, 0-255."""
        return self._t_palette[self][1]

    def blue(self) -> int:
        """Blue component of the color, 0-255."""
        return self._t_palette[self][2]


for _cls in Type.__subclasses__():
    for _field, _table in TYPE_DATA[_cls.__name__].items():
        setattr(_cls, "_t_" + _field, _table)


def _namespace(cls, set_name, all_name):
    data = TYPE_DATA[cls.__name__]
    namespace = SimpleNamespace(**{name: cls(value) for name, value in data["enum"].items() if name != "MAX"})
    namespace.None_ = cls()
    setattr(namespace, all_name, lambda: SetContainer(cls(x) for x in data[set_name]))
    return namespace


UnitTypes = _namespace(UnitType, "unitTypeSet", "allUnitTypes")
UnitTypes.allMacroTypes = lambda: SetContainer(UnitType(x) for x in TYPE_DATA["UnitType"]["macroTypeSet"])
UnitTypes.maxUnitWidth = lambda: max(x.width() for x in UnitTypes.allUnitTypes())
UnitTypes.maxUnitHeight = lambda: max(x.height() for x in UnitTypes.allUnitTypes())
TechTypes = _namespace(TechType, "techTypeSet", "allTechTypes")
UpgradeTypes = _namespace(UpgradeType, "upgradeTypeSet", "allUpgradeTypes")
WeaponTypes = _namespace(WeaponType, "normalWeaponTypeSet", "normalWeaponTypes")
WeaponTypes.specialWeaponTypes = lambda: SetContainer(WeaponType(x) for x in TYPE_DATA["WeaponType"]["specialWeaponTypeSet"])
WeaponTypes.allWeaponTypes = lambda: SetContainer((*WeaponTypes.normalWeaponTypes(), *WeaponTypes.specialWeaponTypes(), WeaponType(), WeaponTypes.Unknown))
Races = _namespace(Race, "raceSet", "allRaces")
PlayerTypes = _namespace(PlayerType, "playerTypeSet", "allPlayerTypes")
GameTypes = _namespace(GameType, "gameTypeSet", "allGameTypes")
DamageTypes = _namespace(DamageType, "typeSet", "allDamageTypes")
ExplosionTypes = _namespace(ExplosionType, "explosionTypeSet", "allExplosionTypes")
UnitSizeTypes = _namespace(UnitSizeType, "unitSizeTypeSet", "allUnitSizeTypes")
BulletTypes = _namespace(BulletType, "bulletTypeSet", "allBulletTypes")
Errors = _namespace(Error, "typeSet", "allErrors")
Orders = _namespace(Order, "orderSet", "allOrders")
UnitCommandTypes = _namespace(UnitCommandType, "unitCommandTypeSet", "allUnitCommandTypes")
Colors = SimpleNamespace(**{name: Color(value) for name, value in TYPE_DATA["Color"]["constants"].items()})

_NO_UNIT = UnitTypes.None_
_NO_TECH = TechTypes.None_
_NO_WEAPON = WeaponTypes.None_
_NO_RACE = Races.None_
_TARGETS_UNIT, _TARGETS_POSITION = 1, 2
_ARCHON_TYPES = (UnitTypes.Protoss_Dark_Archon, UnitTypes.Protoss_Archon)
_LURKER_TYPES = (UnitTypes.Zerg_Lurker_Egg, UnitTypes.Zerg_Lurker)
_PERSONNEL_CLOAKERS = (
    UnitTypes.Terran_Ghost, UnitTypes.Hero_Sarah_Kerrigan, UnitTypes.Hero_Infested_Kerrigan,
    UnitTypes.Hero_Samir_Duran, UnitTypes.Hero_Alexei_Stukov, UnitTypes.Hero_Infested_Duran,
)
_FIELD_CLOAKERS = (UnitTypes.Terran_Wraith, UnitTypes.Hero_Tom_Kazansky)
_AMMO_ATTACKERS = (
    UnitTypes.Protoss_Carrier, UnitTypes.Hero_Gantrithor, UnitTypes.Protoss_Reaver, UnitTypes.Hero_Warbringer,
    UnitTypes.Terran_Nuclear_Missile,
)
_REFINERIES = (UnitTypes.Terran_Refinery, UnitTypes.Zerg_Extractor, UnitTypes.Protoss_Assimilator)
_EXTRA_HEROES = (UnitTypes.Hero_Dark_Templar, UnitTypes.Terran_Civilian)
_CRYSTALS = (UnitTypes.Powerup_Uraj_Crystal, UnitTypes.Powerup_Khalis_Crystal)
_BEACONS = (UnitTypes.Special_Zerg_Beacon, UnitTypes.Special_Terran_Beacon, UnitTypes.Special_Protoss_Beacon)
_FLAG_BEACONS = (
    UnitTypes.Special_Zerg_Flag_Beacon, UnitTypes.Special_Terran_Flag_Beacon,
    UnitTypes.Special_Protoss_Flag_Beacon,
)
_SPELLS = (UnitTypes.Spell_Dark_Swarm, UnitTypes.Spell_Disruption_Web, UnitTypes.Spell_Scanner_Sweep)
_CREEP_COLONIES = (UnitTypes.Zerg_Creep_Colony, UnitTypes.Zerg_Spore_Colony, UnitTypes.Zerg_Sunken_Colony)
_LARVA_PRODUCERS = (UnitTypes.Zerg_Hatchery, UnitTypes.Zerg_Lair, UnitTypes.Zerg_Hive)
_MINERAL_FIELDS = (
    UnitTypes.Resource_Mineral_Field, UnitTypes.Resource_Mineral_Field_Type_2,
    UnitTypes.Resource_Mineral_Field_Type_3,
)
_CRITTERS = (
    UnitTypes.Critter_Rhynadon, UnitTypes.Critter_Bengalaas, UnitTypes.Critter_Scantid,
    UnitTypes.Critter_Kakaru, UnitTypes.Critter_Ragnasaur, UnitTypes.Critter_Ursadon,
)
_ADDON_BUILDERS = (
    UnitTypes.Terran_Command_Center, UnitTypes.Terran_Factory, UnitTypes.Terran_Starport,
    UnitTypes.Terran_Science_Facility,
)
_LOBBY_PLAYER_TYPES = (
    PlayerTypes.EitherPreferComputer, PlayerTypes.EitherPreferHuman, PlayerTypes.RescuePassive,
    PlayerTypes.RescueActive, PlayerTypes.Neutral,
)
_GAME_PLAYER_TYPES = (
    PlayerTypes.Player, PlayerTypes.Computer, PlayerTypes.RescuePassive, PlayerTypes.RescueActive,
    PlayerTypes.Neutral,
)

_REPR_NAMES: dict[type, dict[int, str]] = {}
for _cls in (UnitType, TechType, UpgradeType, WeaponType, Race, PlayerType, GameType, DamageType, ExplosionType,
             UnitSizeType, BulletType, Error, Order, UnitCommandType, Color):
    _names = _REPR_NAMES[_cls] = {}
    for _name, _value in vars(globals()[_cls.__name__ + "s"]).items():
        if type(_value) is _cls and _name != "None":
            _names.setdefault(int(_value), _name)

__all__ = ["Type", "UnitType", "UnitTypes", "TechType", "TechTypes", "UpgradeType", "UpgradeTypes", "WeaponType", "WeaponTypes", "Race", "Races", "PlayerType", "PlayerTypes", "GameType", "GameTypes", "DamageType", "DamageTypes", "ExplosionType", "ExplosionTypes", "UnitSizeType", "UnitSizeTypes", "BulletType", "BulletTypes", "Error", "Errors", "Order", "Orders", "UnitCommandType", "UnitCommandTypes"]
__all__ += ["Color", "Colors"]
