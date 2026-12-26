# Every file of the BWAPI source this build changes, as a path under the source root. Each has a function
# bwrapi_patch_<file name without extension> below that changes its text; BWAPI is built from the source as it is for anything else.
# CMakeLists.txt takes its dependencies from here, and bwapi/THIRD_PARTY_NOTICES.md names these files.
set(BWRAPI_PATCHED_CLIENT_FILES
    BWAPIClient/Source/Client.cpp
    BWAPIClient/Source/GameImpl.cpp
    BWAPIClient/Source/PlayerImpl.cpp
    BWAPIClient/Source/UnitImpl.cpp
    Shared/PlayerShared.cpp)
set(BWRAPI_PATCHED_UPSTREAM_FILES
    ${BWRAPI_PATCHED_CLIENT_FILES}
    include/BWAPI/Client/CommandTemp.h
    BWAPI/Source/BWAPI/CommandOptimizer.cpp)

# Replaces `anchor`, which must be found COUNT (default 1) times in the text of `text_variable`, so that a source the pinned commit
# no longer has fails the configure here and not in the compiler. An anchor is a whole line, or a literal inside one.
function(bwrapi_replace_anchor text_variable anchor replacement)
    cmake_parse_arguments(PARSE_ARGV 3 ARG "" "COUNT" "")
    if(NOT DEFINED ARG_COUNT)
        set(ARG_COUNT 1)
    endif()
    string(LENGTH "${anchor}" _anchor_length)
    string(LENGTH "${${text_variable}}" _length)
    string(REPLACE "${anchor}" "" _without "${${text_variable}}")
    string(LENGTH "${_without}" _without_length)
    math(EXPR _found "(${_length} - ${_without_length}) / ${_anchor_length}")
    if(NOT _found EQUAL ARG_COUNT)
        message(FATAL_ERROR
            "BWAPI patch of ${BWRAPI_PATCH_FILE}: found ${_found} times, expected ${ARG_COUNT}, the anchor:\n${anchor}")
    endif()
    string(REPLACE "${anchor}" "${replacement}" _patched "${${text_variable}}")
    set(${text_variable} "${_patched}" PARENT_SCOPE)
endfunction()

function(bwrapi_write_if_changed path text)
    if(EXISTS "${path}")
        file(READ "${path}" _current)
        if(_current STREQUAL text)
            return()
        endif()
    endif()
    file(WRITE "${path}" "${text}")
endfunction()

# Writes `file` of the BWAPI source at `upstream`, changed by its patch function, to `output`.
function(bwrapi_apply_patch upstream file output)
    list(FIND BWRAPI_PATCHED_UPSTREAM_FILES "${file}" _listed)
    if(_listed LESS 0)
        message(FATAL_ERROR "${file} is not in BWRAPI_PATCHED_UPSTREAM_FILES")
    endif()
    set(BWRAPI_PATCH_FILE "${file}")
    get_filename_component(_name "${file}" NAME_WE)
    file(READ "${upstream}/${file}" _text)
    string(REPLACE "\r\n" "\n" _text "${_text}")
    cmake_language(CALL bwrapi_patch_${_name} _text)
    bwrapi_write_if_changed("${output}" "${_text}")
endfunction()

# The module host (loader/common/module_host.cpp) defines the functions the patched Client sources call, and every BWRAPI program that
# runs on BWAPIClient links it.
#
# GameImpl.cpp:
# - a unit command takes effect in the module's GameData as GameImpl::addToCommandBuffer does in BWAPI.dll, every event at once;
# - a game command records how many unit commands came before it, as BWAPI.dll runs both in the order of the calls;
# - a command past the capacity of the GameData's lists is dropped instead of written past them;
# - setAlliance and setVision name a player by its GameData row, as the neutral player has no ID;
# - the interface events run where the module host runs them, after the frame's callbacks, as GameImpl::update does;
# - onMatchStart takes the initial state and the static units of a module from the match's first frame when the server knows it,
#   as BWAPI.dll fixes them then.
function(bwrapi_patch_GameImpl text_variable)
    set(_text "${${text_variable}}")
    bwrapi_replace_anchor(_text "    this->processInterfaceEvents(); // Note sure if this should go here?\n" "")
    bwrapi_replace_anchor(_text "namespace BWAPI\n{\n  GameImpl::GameImpl(GameData* _data)\n"
        "namespace BWAPI\n{\n  void bwrapi_note_game_command(GameData& data);\n  int bwrapi_player_row(Player player);\n  void bwrapi_show_initial_units(GameData& data, bool begin);\n  void bwrapi_static_units(GameData& data, Unitset& minerals, Unitset& geysers, Unitset& neutrals);\n  GameImpl::GameImpl(GameData* _data)\n")
    bwrapi_replace_anchor(_text "    for(int i = 0; i < data->initialUnitCount; ++i)\n    {\n      if (unitVector[i].exists())\n"
        "    bwrapi_show_initial_units(*data, true);\n    for(int i = 0; i < data->initialUnitCount; ++i)\n    {\n      if (unitVector[i].exists())\n")
    bwrapi_replace_anchor(_text "      unitVector[i].saveInitialState();\n    }\n"
        "      unitVector[i].saveInitialState();\n    }\n    bwrapi_show_initial_units(*data, false);\n")
    bwrapi_replace_anchor(_text "    staticNeutralUnits = neutralUnits;\n"
        "    staticNeutralUnits = neutralUnits;\n    bwrapi_static_units(*data, staticMinerals, staticGeysers, staticNeutralUnits);\n")
    bwrapi_replace_anchor(_text "    assert(data->commandCount < GameData::MAX_COMMANDS);\n    data->commands[data->commandCount] = c;\n"
        "    if (data->commandCount >= GameData::MAX_COMMANDS)\n      return -1;\n    bwrapi_note_game_command(*data);\n    data->commands[data->commandCount] = c;\n")
    bwrapi_replace_anchor(_text "    assert(data->unitCommandCount < GameData::MAX_UNIT_COMMANDS);\n"
        "    if (data->unitCommandCount >= GameData::MAX_UNIT_COMMANDS)\n      return -1;\n")
    bwrapi_replace_anchor(_text
        "    addCommand(BWAPIC::Command(BWAPIC::CommandType::SetAllies, player->getID(), allied ? (alliedVictory ? 2 : 1) : 0));\n"
        "    addCommand(BWAPIC::Command(BWAPIC::CommandType::SetAllies, bwrapi_player_row(player), allied ? (alliedVictory ? 2 : 1) : 0));\n")
    bwrapi_replace_anchor(_text
        "    addCommand(BWAPIC::Command(BWAPIC::CommandType::SetVision, player->getID(), enabled ? 1 : 0));\n"
        "    addCommand(BWAPIC::Command(BWAPIC::CommandType::SetVision, bwrapi_player_row(player), enabled ? 1 : 0));\n")
    set(${text_variable} "${_text}" PARENT_SCOPE)
endfunction()

# PlayerShared.cpp: the neutral player has getID() -1, as BWAPI.dll numbers only the playable slots.
function(bwrapi_patch_PlayerShared text_variable)
    set(_text "${${text_variable}}")
    bwrapi_replace_anchor(_text "  int PlayerImpl::getID() const\n  {\n    return id;\n"
        "  int PlayerImpl::getID() const\n  {\n    return self->isNeutral ? -1 : id;\n")
    set(${text_variable} "${_text}" PARENT_SCOPE)
endfunction()

# PlayerImpl.cpp:
# - Player::getForce asks bwrapi_force_of_player, so a Player gives the force BWAPI.dll gives it while Game::getForce(id) stays the bot's call;
# - Player::isAlly and isEnemy are false toward a player without an ID, the slots BWAPI.dll keeps outside getPlayers.
function(bwrapi_patch_PlayerImpl text_variable)
    set(_text "${${text_variable}}")
    bwrapi_replace_anchor(_text "namespace BWAPI\n{\n  PlayerImpl::PlayerImpl(int _id)\n"
        "namespace BWAPI\n{\n  Force bwrapi_force_of_player(int force);\n  PlayerImpl::PlayerImpl(int _id)\n")
    bwrapi_replace_anchor(_text "    return Broodwar->getForce(self->force);\n"
        "    return bwrapi_force_of_player(self->force);\n")
    foreach(_relation IN ITEMS isAlly isEnemy)
        bwrapi_replace_anchor(_text "    return self->${_relation}[player->getID()];\n"
            "    return static_cast<unsigned>(player->getID()) < sizeof(self->${_relation}) && self->${_relation}[player->getID()];\n")
    endforeach()
    set(${text_variable} "${_text}" PARENT_SCOPE)
endfunction()

# UnitImpl.cpp:
# - a unit command takes effect in the module's GameData at once (latency compensation);
# - a unit command is the last command of the unit that runs it (a Hatchery's larva) and of an archon merge's partner, as
#   UnitImpl::prepareIssueCommand records it, and a unit GameImpl::issueCommand(Unitset) groups is checked only as grouped.
function(bwrapi_patch_UnitImpl text_variable)
    set(_text "${${text_variable}}")
    bwrapi_replace_anchor(_text "#include \"Command.h\"\n"
        "namespace BWAPI\n{\n  void bwrapi_issue_latency_compensation(const UnitCommand& command);\n  bool bwrapi_can_issue_command(const UnitInterface& unit, const UnitCommand& command);\n}\n")
    bwrapi_replace_anchor(_text "    if ( !canIssueCommand(command) )\n"
        "    if ( !bwrapi_can_issue_command(*this, command) )\n")
    bwrapi_replace_anchor(_text "    Command{ command }.execute();\n" "    bwrapi_issue_latency_compensation(command);\n")
    bwrapi_replace_anchor(_text "    lastCommandFrame = Broodwar->getFrameCount();\n    lastCommand      = command;\n"
        "    for (Unit given : { command.unit, command.type == UnitCommandTypes::Use_Tech_Unit && (command.extra == TechTypes::Archon_Warp || command.extra == TechTypes::Dark_Archon_Meld) ? command.target : nullptr })\n    {\n      if ( !given )\n        continue;\n      static_cast<UnitImpl*>(given)->lastCommandFrame = Broodwar->getFrameCount();\n      static_cast<UnitImpl*>(given)->lastCommand      = command;\n    }\n")
    set(${text_variable} "${_text}" PARENT_SCOPE)
endfunction()

# Client.cpp:
# - Client::connect makes its Game with bwrapi_new_game, a ModuleGame, and replaces the one of the last connection, which a disconnect leaves
#   to the loader, whose module still runs on it until the loader closes the match;
# - Client::connect takes a target server process id and tells why a connection failed;
# - Client::connect maps the server's whole mapping, the GameData and the module channel past it;
# - Client::connect opens the objects loader/common/bwapi_object_names.h names.
function(bwrapi_patch_Client text_variable)
    set(_text "${${text_variable}}")
    bwrapi_replace_anchor(_text "#include <BWAPI/Client/Client.h>\n"
        "#include <BWAPI/Client/Client.h>\n#include \"bwapi_object_names.h\"\n")
    bwrapi_replace_anchor(_text "\"Local\\\\bwapi_shared_memory_game_list\"" "BWRAPI_GAME_TABLE_NAME")
    bwrapi_replace_anchor(_text "\"Local\\\\bwapi_shared_memory_\"" "BWRAPI_GAME_DATA_NAME_PREFIX")
    bwrapi_replace_anchor(_text "\"\\\\\\\\.\\\\pipe\\\\bwapi_pipe_\"" "BWRAPI_PIPE_NAME_PREFIX")
    bwrapi_replace_anchor(_text "  Client BWAPIClient;\n"
        "  Client BWAPIClient;\n  Game* bwrapi_new_game(GameData* data);\n  extern const SIZE_T bwrapi_game_data_mapping_size;\n  DWORD bwrapi_target_server_pid = 0;\n  DWORD bwrapi_connected_server_pid = 0;\n  int bwrapi_connect_failure = 0;\n")
    bwrapi_replace_anchor(_text
        "    data = static_cast<GameData*>( MapViewOfFile(mapFileHandle, FILE_MAP_WRITE | FILE_MAP_READ, 0, 0, sizeof(GameData)) );\n"
        "    data = static_cast<GameData*>( MapViewOfFile(mapFileHandle, FILE_MAP_WRITE | FILE_MAP_READ, 0, 0, bwrapi_game_data_mapping_size) );\n")
    bwrapi_replace_anchor(_text "    BWAPI::BroodwarPtr = new GameImpl(data);\n"
        "    BWAPI::BroodwarPtr = bwrapi_new_game(data);\n")
    bwrapi_replace_anchor(_text
        "    std::cout << \"Disconnected\" << std::endl;\n\n    if ( BWAPI::BroodwarPtr )\n      delete static_cast<GameImpl*>(BWAPI::BroodwarPtr);\n    BWAPI::BroodwarPtr = nullptr;\n"
        "    std::cout << \"Disconnected\" << std::endl;\n")
    bwrapi_replace_anchor(_text "    this->connected = true;\n    return true;\n"
        "    bwrapi_connected_server_pid = serverProcID;\n    this->connected = true;\n    return true;\n")
    bwrapi_replace_anchor(_text "    int serverProcID    = -1;\n"
        "    bwrapi_connect_failure = 0;\n    int serverProcID    = -1;\n")
    bwrapi_replace_anchor(_text
        "      if (gameTable->gameInstances[i].serverProcessID != 0 && !gameTable->gameInstances[i].isConnected)\n"
        "      if (gameTable->gameInstances[i].serverProcessID != 0 && !gameTable->gameInstances[i].isConnected &&\n          (bwrapi_target_server_pid == 0 || gameTable->gameInstances[i].serverProcessID == bwrapi_target_server_pid))\n")
    # Each message of a failed connection, with the number bwrapi_connect_failure gets before it.
    foreach(_failure IN ITEMS
            "1|      std::cerr << \"Game table mapping not found.\" << std::endl"
            "2|      std::cerr << \"No server proc ID\" << std::endl"
            "4|      std::cerr << \"Error: Client and Server are not compatible!\" << std::endl"
            "3|      std::cerr << \"Unable to map Game table.\" << std::endl"
            "3|      std::cerr << \"Unable to open communications pipe: \" << communicationPipe.str() << std::endl"
            "3|      std::cerr << \"Unable to open shared memory mapping: \" << sharedMemoryName.str() << std::endl"
            "3|      std::cerr << \"Unable to map game data.\" << std::endl"
            "3|        std::cerr << \"Unable to read pipe object.\" << std::endl")
        string(REGEX MATCH "^([0-9])\\|( *)(.*)$" _unused "${_failure}")
        bwrapi_replace_anchor(_text "\n${CMAKE_MATCH_2}${CMAKE_MATCH_3};\n"
            "\n${CMAKE_MATCH_2}bwrapi_connect_failure = ${CMAKE_MATCH_1};\n${CMAKE_MATCH_2}${CMAKE_MATCH_3};\n")
    endforeach()
    set(${text_variable} "${_text}" PARENT_SCOPE)
endfunction()

# CommandTemp.h: the training queue stays inside its five slots: a Train or Morph on a full queue, a Cancel_Train on an empty one and a
# Cancel_Train_Slot outside slots 1-4 change nothing there instead of writing past the array.
function(bwrapi_patch_CommandTemp text_variable)
    set(_text "${${text_variable}}")
    set(_push "unit->self->trainingQueue[unit->self->trainingQueueCount++] =")
    set(_room "if (unit->self->trainingQueueCount >= 0 && unit->self->trainingQueueCount < 5) ")
    bwrapi_replace_anchor(_text "        ${_push} unitType;\n" "        ${_room}${_push} unitType;\n")
    bwrapi_replace_anchor(_text "              ${_push} morphType;\n" "              ${_room}${_push} morphType;\n")
    bwrapi_replace_anchor(_text "    case UnitCommandTypes::Cancel_Train: {\n      switch(eventType)\n"
        "    case UnitCommandTypes::Cancel_Train: {\n      if (eventType != EventType::Finish && (unit->self->trainingQueueCount < 1 || unit->self->trainingQueueCount > 5))\n        break;\n      switch(eventType)\n")
    bwrapi_replace_anchor(_text
        "        if (eventType == EventType::Resource)\n        {\n          UnitType unitType{ unit->self->trainingQueue[command.extra] };\n"
        "        if (eventType == EventType::Resource && command.extra > 0 && command.extra < 5)\n        {\n          UnitType unitType{ unit->self->trainingQueue[command.extra] };\n")
    set(${text_variable} "${_text}" PARENT_SCOPE)
endfunction()

# CommandOptimizer.cpp, for the server, which keeps the game's units as client-side units: the enemy test of a target and handing out a
# group of up to 12 units go to the server (command.cpp), and the last immediate command it records again is BWAPI.dll's own bookkeeping.
function(bwrapi_patch_CommandOptimizer text_variable)
    set(_text "${${text_variable}}")
    bwrapi_replace_anchor(_text "#include \"UnitImpl.h\"\n#include \"GameImpl.h\"\n#include <BW/OrderTypes.h>\n#include \"../DLLMain.h\"\n"
        "#include <BWAPI/Unit.h>\n#include <vector>\n\nnamespace BWAPI\n{\n  bool bwrapi_is_enemy_of_self(Unit unit);\n  void bwrapi_execute_group(const std::vector<Unit>& units, const UnitCommand& command);\n}\n")
    bwrapi_replace_anchor(_text
        "    if (thisType.canAttack() && utarg && Broodwar->self() && Broodwar->self()->isEnemy(utarg->getPlayer()))\n"
        "    if (thisType.canAttack() && utarg && bwrapi_is_enemy_of_self(utarg))\n")
    bwrapi_replace_anchor(_text
        "  // Set last immediate command again in case it was altered when inserting it into the optimizer\n  static_cast<UnitImpl*>(command.unit)->setLastImmediateCommand(command);\n"
        "")
    # A full group of 12 and the rest of the units, which differ by their indentation.
    foreach(_indent IN ITEMS "          " "        ")
        bwrapi_replace_anchor(_text
            "\n${_indent}// Select the group\n${_indent}BW::Orders::Select sel(groupOf12);\n${_indent}QueueGameCommand(&sel, sel.size());\n${_indent}BroodwarImpl.apmCounter.addSelect();\n"
            "\n")
        bwrapi_replace_anchor(_text
            "\n${_indent}BroodwarImpl.executeCommand(UnitCommand(unit, i, t, pos.x, pos.y, e));\n"
            "\n${_indent}bwrapi_execute_group(groupOf12, UnitCommand(unit, i, t, pos.x, pos.y, e));\n")
    endforeach()
    set(${text_variable} "${_text}" PARENT_SCOPE)
endfunction()

# Writes the patched BWAPIClient sources `output_dir` takes from `upstream`: GameImpl.cpp, Client.cpp, PlayerImpl.cpp, UnitImpl.cpp and
# Shared/PlayerShared.cpp, with bwapi_object_names.h.
function(bwrapi_patch_bwapi44_client upstream output_dir)
    file(MAKE_DIRECTORY "${output_dir}")
    foreach(_file IN LISTS BWRAPI_PATCHED_CLIENT_FILES)
        get_filename_component(_name "${_file}" NAME)
        bwrapi_apply_patch("${upstream}" "${_file}" "${output_dir}/${_name}")
    endforeach()
    file(READ "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../loader/common/bwapi_object_names.h" _names)
    bwrapi_write_if_changed("${output_dir}/bwapi_object_names.h" "${_names}")
endfunction()

function(bwrapi_patch_bwapi44_command_temp upstream include_dir)
    file(MAKE_DIRECTORY "${include_dir}/BWAPI/Client")
    bwrapi_apply_patch("${upstream}" include/BWAPI/Client/CommandTemp.h "${include_dir}/BWAPI/Client/CommandTemp.h")
endfunction()

function(bwrapi_patch_bwapi44_command_optimizer upstream output_dir)
    set(_source "${upstream}/BWAPI/Source/BWAPI")
    file(MAKE_DIRECTORY "${output_dir}")
    file(READ "${_source}/CommandOptimizer.h" _header)
    bwrapi_write_if_changed("${output_dir}/CommandOptimizer.h" "${_header}")
    bwrapi_apply_patch("${upstream}" BWAPI/Source/BWAPI/CommandOptimizer.cpp "${output_dir}/CommandOptimizer.cpp")
endfunction()
