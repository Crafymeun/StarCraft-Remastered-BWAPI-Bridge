#pragma once

// The names the server and its clients, loaders and referee meet by. A build may define BWRAPI_OBJECT_NAME_TAG to put a prefix before
// each, which keeps its servers and clients apart from the ones of an installed BWAPI and from a running game.
#ifndef BWRAPI_OBJECT_NAME_TAG
#define BWRAPI_OBJECT_NAME_TAG
#endif

#define BWRAPI_GAME_TABLE_NAME "Local\\" BWRAPI_OBJECT_NAME_TAG "bwapi_shared_memory_game_list"
#define BWRAPI_GAME_DATA_NAME_PREFIX "Local\\" BWRAPI_OBJECT_NAME_TAG "bwapi_shared_memory_"
#define BWRAPI_PIPE_NAME_PREFIX "\\\\.\\pipe\\" BWRAPI_OBJECT_NAME_TAG "bwapi_pipe_"
// The names of the game's own objects, each followed by the process id of the game.
#define BWRAPI_ADVERTISEMENT_EVENT_NAME_PREFIX "Local\\" BWRAPI_OBJECT_NAME_TAG "bwapi_tournament_advertisement_"
#define BWRAPI_REFEREE_PIPE_NAME_PREFIX "\\\\.\\pipe\\" BWRAPI_OBJECT_NAME_TAG "bwrapi_tournament_"
#define BWRAPI_SERVER_MUTEX_NAME_PREFIX "Local\\" BWRAPI_OBJECT_NAME_TAG "bwrapi_bwapi_server_"
