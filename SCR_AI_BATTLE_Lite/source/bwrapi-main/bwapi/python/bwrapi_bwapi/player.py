# SPDX-License-Identifier: LGPL-3.0-only
"""BWAPI Player over a PlayerData row of the shared memory."""

from __future__ import annotations

from typing import TYPE_CHECKING

from .containers import Unitset
from .gamedata import decode_text
from .input_text import Text
from .interface import Interface
from .position import TilePosition
from .types import (Color, Colors, PlayerType, Race, TechType, UnitType, UnitTypes, UpgradeType, UpgradeTypes,
                    WeaponType, WeaponTypes)

if TYPE_CHECKING:
    from .force import Force
    from .game import Game

_ALL_UNITS = UnitTypes.AllUnits
_SUPPLY_RACE_COUNT = 3
_ENERGY_UPGRADES = {
    UnitTypes.Protoss_Arbiter: UpgradeTypes.Khaydarin_Core,
    UnitTypes.Protoss_Corsair: UpgradeTypes.Argus_Jewel,
    UnitTypes.Protoss_Dark_Archon: UpgradeTypes.Argus_Talisman,
    UnitTypes.Protoss_High_Templar: UpgradeTypes.Khaydarin_Amulet,
    UnitTypes.Terran_Ghost: UpgradeTypes.Moebius_Reactor,
    UnitTypes.Terran_Battlecruiser: UpgradeTypes.Colossus_Reactor,
    UnitTypes.Terran_Science_Vessel: UpgradeTypes.Titan_Reactor,
    UnitTypes.Terran_Wraith: UpgradeTypes.Apollo_Reactor,
    UnitTypes.Terran_Medic: UpgradeTypes.Caduceus_Reactor,
    UnitTypes.Zerg_Defiler: UpgradeTypes.Metasynaptic_Node,
    UnitTypes.Zerg_Queen: UpgradeTypes.Gamete_Meiosis,
}
_SPEED_UPGRADES = {
    UnitTypes.Terran_Vulture: UpgradeTypes.Ion_Thrusters,
    UnitTypes.Zerg_Overlord: UpgradeTypes.Pneumatized_Carapace,
    UnitTypes.Zerg_Zergling: UpgradeTypes.Metabolic_Boost,
    UnitTypes.Zerg_Hydralisk: UpgradeTypes.Muscular_Augments,
    UnitTypes.Protoss_Zealot: UpgradeTypes.Leg_Enhancements,
    UnitTypes.Protoss_Shuttle: UpgradeTypes.Gravitic_Drive,
    UnitTypes.Protoss_Observer: UpgradeTypes.Gravitic_Boosters,
    UnitTypes.Protoss_Scout: UpgradeTypes.Gravitic_Thrusters,
    UnitTypes.Zerg_Ultralisk: UpgradeTypes.Anabolic_Synthesis,
}
_RANGE_UPGRADES = {
    WeaponTypes.Gauss_Rifle: (UpgradeTypes.U_238_Shells, 32),
    WeaponTypes.Needle_Spines: (UpgradeTypes.Grooved_Spines, 32),
    WeaponTypes.Phase_Disruptor: (UpgradeTypes.Singularity_Charge, 64),
    WeaponTypes.Hellfire_Missile_Pack: (UpgradeTypes.Charon_Boosters, 96),
}
_SIGHT_UPGRADES = {
    UnitTypes.Terran_Ghost: UpgradeTypes.Ocular_Implants,
    UnitTypes.Zerg_Overlord: UpgradeTypes.Antennae,
    UnitTypes.Protoss_Observer: UpgradeTypes.Sensor_Array,
    UnitTypes.Protoss_Scout: UpgradeTypes.Apial_Sensors,
}
_PLAYER_10_COLOR, _PLAYER_11_COLOR, _PLAYER_12_COLOR = 136, 134, 51
_TEXT_COLORS = {
    Colors.Red: Text.BrightRed,
    Colors.Blue: Text.Blue,
    Colors.Teal: Text.Teal,
    Colors.Purple: Text.Purple,
    Colors.Orange: Text.Orange,
    Colors.Brown: Text.Brown,
    Colors.White: Text.PlayerWhite,
    Colors.Yellow: Text.PlayerYellow,
    Colors.Green: Text.DarkGreen,
    _PLAYER_10_COLOR: Text.LightYellow,
    _PLAYER_11_COLOR: Text.Tan,
    _PLAYER_12_COLOR: Text.GreyBlue,
}


class Player(Interface):
    """A player of the match, backed by its row of the shared player table; the neutral player and observers are
    players too."""

    __slots__ = ("game", "_id", "_d", "_units")

    def __init__(self, game: Game, player_id: int) -> None:
        self.game = game
        self._id = player_id
        self._d = game._data.players[player_id]
        self._units = Unitset()
        self._client_info = None
        self._interface_events = None

    def __repr__(self) -> str:
        return f"Player({self._id}, {self.getName()!r})"

    def getID(self) -> int:
        """ID of the player: its index in the player table."""
        return self._id

    def getName(self) -> str:
        """Name of the player."""
        return decode_text(self._d.name)

    def getUnits(self) -> Unitset:
        """Accessible units owned by the player, as a new set."""
        return Unitset(self._units)

    def getRace(self) -> Race:
        """Race of the player."""
        return Race(self._d.race)

    def getType(self) -> PlayerType:
        """Player type: human, computer, neutral, and so on."""
        return PlayerType(self._d.type)

    def getForce(self) -> Force | None:
        """Force (team) the player belongs to, or None."""
        return self.game.getForce(self._d.force)

    def isAlly(self, player: Player | None) -> bool:
        """True when this player is allied with player; False for None."""
        return player is not None and self._d.isAlly[player.getID()]

    def isEnemy(self, player: Player | None) -> bool:
        """True when this player is an enemy of player; False for None."""
        return player is not None and self._d.isEnemy[player.getID()]

    def isNeutral(self) -> bool:
        """True for the neutral player."""
        return self._d.isNeutral

    def getStartLocation(self) -> TilePosition:
        """Start location of the player in tile coordinates."""
        return TilePosition(self._d.startLocationX, self._d.startLocationY)

    def isVictorious(self) -> bool:
        """True when the player has won the match."""
        return self._d.isVictorious

    def isDefeated(self) -> bool:
        """True when the player has been defeated."""
        return self._d.isDefeated

    def leftGame(self) -> bool:
        """True when the player has left the game."""
        return self._d.leftGame

    def isObserver(self) -> bool:
        """True when the player only observes and takes no part in the match."""
        return not self._d.isParticipating

    def minerals(self) -> int:
        """Minerals the player currently has."""
        return self._d.minerals

    def gas(self) -> int:
        """Vespene gas the player currently has."""
        return self._d.gas

    def gatheredMinerals(self) -> int:
        """Total minerals the player has gathered, starting resources included."""
        return self._d.gatheredMinerals

    def gatheredGas(self) -> int:
        """Total gas the player has gathered, starting resources included."""
        return self._d.gatheredGas

    def repairedMinerals(self) -> int:
        """Minerals the player has spent on repairs (Terran players only)."""
        return self._d.repairedMinerals

    def repairedGas(self) -> int:
        """Gas the player has spent on repairs (Terran players only)."""
        return self._d.repairedGas

    def refundedMinerals(self) -> int:
        """Minerals refunded to the player by cancelled constructions, trainings and research."""
        return self._d.refundedMinerals

    def refundedGas(self) -> int:
        """Gas refunded to the player by cancelled constructions, trainings and research."""
        return self._d.refundedGas

    def spentMinerals(self) -> int:
        """Minerals the player has spent, not counting repairs."""
        d = self._d
        return d.gatheredMinerals + d.refundedMinerals - d.minerals - d.repairedMinerals

    def spentGas(self) -> int:
        """Gas the player has spent, not counting repairs."""
        d = self._d
        return d.gatheredGas + d.refundedGas - d.gas - d.repairedGas

    def supplyTotal(self, race: Race | None = None) -> int:
        """Total supply available for race (default: the player's race), in half-supply units: the game's displayed
        value times 2."""
        race = self._supply_race(race)
        return self._d.supplyTotal[race] if 0 <= race < _SUPPLY_RACE_COUNT else 0

    def supplyUsed(self, race: Race | None = None) -> int:
        """Supply in use for race (default: the player's race), in half-supply units: the game's displayed value
        times 2."""
        race = self._supply_race(race)
        return self._d.supplyUsed[race] if 0 <= race < _SUPPLY_RACE_COUNT else 0

    def _supply_race(self, race) -> int:
        race = Race(race)
        return int(self.getRace() if race == Race() else race)

    def _count(self, counts, unit) -> int:
        unit = int(UnitType(unit))
        return counts[unit] if 0 <= unit < len(counts) else 0

    def allUnitCount(self, unit: UnitType = _ALL_UNITS) -> int:
        """Number of units of the given type (default: all types) the player owns, including unfinished ones."""
        return self._count(self._d.allUnitCount, unit)

    def visibleUnitCount(self, unit: UnitType = _ALL_UNITS) -> int:
        """Number of units of the given type (default: all types) of the player that are visible."""
        return self._count(self._d.visibleUnitCount, unit)

    def completedUnitCount(self, unit: UnitType = _ALL_UNITS) -> int:
        """Number of finished units of the given type (default: all types) of the player."""
        return self._count(self._d.completedUnitCount, unit)

    def deadUnitCount(self, unit: UnitType = _ALL_UNITS) -> int:
        """Number of units of the given type (default: all types) the player has lost."""
        return self._count(self._d.deadUnitCount, unit)

    def killedUnitCount(self, unit: UnitType = _ALL_UNITS) -> int:
        """Number of units of the given type (default: all types) the player has killed."""
        return self._count(self._d.killedUnitCount, unit)

    def incompleteUnitCount(self, unit: UnitType = _ALL_UNITS) -> int:
        """Number of unfinished units of the given type (default: all types) of the player."""
        return self.allUnitCount(unit) - self.completedUnitCount(unit)

    def getUnitScore(self) -> int:
        """Unit score of the player, as shown on the score screen."""
        return self._d.totalUnitScore

    def getKillScore(self) -> int:
        """Kill score of the player, as shown on the score screen."""
        return self._d.totalKillScore

    def getBuildingScore(self) -> int:
        """Building score of the player, as shown on the score screen."""
        return self._d.totalBuildingScore

    def getRazingScore(self) -> int:
        """Razing score of the player, as shown on the score screen."""
        return self._d.totalRazingScore

    def getCustomScore(self) -> int:
        """Custom score the map has set for the player."""
        return self._d.customScore

    def getColor(self) -> Color:
        """Color of the player."""
        return Color(self._d.color)

    def getUpgradeLevel(self, upgrade: UpgradeType) -> int:
        """Researched level of the upgrade; 0 when none or the upgrade is invalid."""
        upgrade = UpgradeType(upgrade)
        return self._d.upgradeLevel[upgrade] if upgrade.isValid() else 0

    def getMaxUpgradeLevel(self, upgrade: UpgradeType) -> int:
        """Highest level of the upgrade the player can reach; 0 for an invalid upgrade."""
        upgrade = UpgradeType(upgrade)
        return self._d.maxUpgradeLevel[upgrade] if upgrade.isValid() else 0

    def hasResearched(self, tech: TechType) -> bool:
        """True when the player has researched the tech."""
        tech = TechType(tech)
        return tech.isValid() and self._d.hasResearched[tech]

    def isResearching(self, tech: TechType) -> bool:
        """True while the player is researching the tech."""
        tech = TechType(tech)
        return tech.isValid() and self._d.isResearching[tech]

    def isUpgrading(self, upgrade: UpgradeType) -> bool:
        """True while the player is researching the upgrade."""
        upgrade = UpgradeType(upgrade)
        return upgrade.isValid() and self._d.isUpgrading[upgrade]

    def isResearchAvailable(self, tech: TechType) -> bool:
        """True when the map allows the player to research the tech."""
        tech = TechType(tech)
        return tech.isValid() and self._d.isResearchAvailable[tech]

    def isUnitAvailable(self, unit: UnitType) -> bool:
        """True when the map allows the player to produce the unit type."""
        unit = UnitType(unit)
        return unit.isValid() and self._d.isUnitAvailable[unit]

    def maxEnergy(self, unit: UnitType) -> int:
        """Maximum energy of the unit type for this player, including the energy upgrade."""
        unit = UnitType(unit)
        upgrade = _ENERGY_UPGRADES.get(unit)
        return unit.maxEnergy() + (50 if upgrade is not None and self.getUpgradeLevel(upgrade) > 0 else 0)

    def topSpeed(self, unit: UnitType) -> float:
        """Top speed of the unit type in pixels per frame, including the player's speed upgrade."""
        unit = UnitType(unit)
        speed = unit.topSpeed()
        upgrade = _SPEED_UPGRADES.get(unit)
        if upgrade is not None and self.getUpgradeLevel(upgrade) > 0:
            speed = max(853 / 256, speed + 427 / 256 if unit == UnitTypes.Protoss_Scout else speed * 1.5)
        return speed

    def weaponMaxRange(self, weapon: WeaponType) -> int:
        """Maximum range of the weapon in pixels, including the player's range upgrade."""
        weapon = WeaponType(weapon)
        upgrade, bonus = _RANGE_UPGRADES.get(weapon, (None, 0))
        return weapon.maxRange() + (bonus if upgrade is not None and self.getUpgradeLevel(upgrade) > 0 else 0)

    def sightRange(self, unit: UnitType) -> int:
        """Sight range of the unit type in pixels, including the player's sight upgrade."""
        unit = UnitType(unit)
        upgrade = _SIGHT_UPGRADES.get(unit)
        return 352 if upgrade is not None and self.getUpgradeLevel(upgrade) > 0 else unit.sightRange()

    def weaponDamageCooldown(self, unit: UnitType) -> int:
        """Frames between ground attacks of the unit type, including the player's attack speed upgrade."""
        unit = UnitType(unit)
        cooldown = unit.groundWeapon().damageCooldown()
        if unit == UnitTypes.Zerg_Zergling and self.getUpgradeLevel(UpgradeTypes.Adrenal_Glands) > 0:
            cooldown = min(max(cooldown // 2, 5), 250)
        return cooldown

    def armor(self, unit: UnitType) -> int:
        """Armor of the unit type, including the player's armor upgrades."""
        unit = UnitType(unit)
        armor = unit.armor() + self.getUpgradeLevel(unit.armorUpgrade())
        if (unit == UnitTypes.Zerg_Ultralisk and self.getUpgradeLevel(UpgradeTypes.Chitinous_Plating) > 0) or unit == UnitTypes.Hero_Torrasque:
            armor += 2
        return armor

    def damage(self, wpn: WeaponType) -> int:
        """Damage of one hit of the weapon, including the player's damage upgrades."""
        wpn = WeaponType(wpn)
        return (wpn.damageAmount() + self.getUpgradeLevel(wpn.upgradeType()) * wpn.damageBonus()) * wpn.damageFactor()

    def getTextColor(self) -> Text.Enum:
        """Text color code (Text.Enum) for printing in this player's color."""
        return _TEXT_COLORS.get(self.getColor(), Text.Default)

    def hasUnitTypeRequirement(self, unit: UnitType, amount: int = 1) -> bool:
        """True when the player has at least amount finished units of the type. A Lair or Hive also satisfies a
        Hatchery requirement (Hive for a Lair, Greater Spire for a Spire), and UnitTypes.None_ is always
        satisfied."""
        unit = UnitType(unit)
        if unit == UnitTypes.None_:
            return True
        if unit == UnitTypes.Zerg_Hatchery:
            return (self.completedUnitCount(UnitTypes.Zerg_Hatchery) + self.allUnitCount(UnitTypes.Zerg_Lair)
                    + self.allUnitCount(UnitTypes.Zerg_Hive)) >= amount
        if unit == UnitTypes.Zerg_Lair:
            return self.completedUnitCount(UnitTypes.Zerg_Lair) + self.allUnitCount(UnitTypes.Zerg_Hive) >= amount
        if unit == UnitTypes.Zerg_Spire:
            return self.completedUnitCount(UnitTypes.Zerg_Spire) + self.allUnitCount(UnitTypes.Zerg_Greater_Spire) >= amount
        return self.completedUnitCount(unit) >= amount
