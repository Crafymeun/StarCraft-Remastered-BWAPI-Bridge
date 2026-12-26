#pragma once

#include <BWAPI/Client/PlayerImpl.h>
#include <BWAPI/Client/UnitImpl.h>

namespace BWAPI {
template <class UnitImpl, class PlayerImpl>
class CommandTemp;
// CommandTemp::insertIntoCommandBuffer names the buffered command Command, as BWAPI.dll's Command.h does.
using Command = CommandTemp<UnitImpl, PlayerImpl>;
}  // namespace BWAPI

#include <BWAPI/Client/CommandTemp.h>
