#pragma once

// The compiler leaves a function this size out of line, and the projection calls these once for every unit.
#define BWRAPI_FORCEINLINE [[msvc::forceinline]]
