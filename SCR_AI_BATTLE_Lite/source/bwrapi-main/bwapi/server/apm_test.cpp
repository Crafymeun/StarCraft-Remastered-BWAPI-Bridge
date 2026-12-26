#include "apm.h"
#include "bwapi44_check.h"

int main() {
  using BWRAPI::Bwapi44::ApmCounter;
  using BWRAPI::Bwapi44::Test::finish;

  ApmCounter apm;
  apm.update(0);
  CHECK(apm.apm(false) == 0 && apm.apm(true) == 0);
  apm.add(0, 100);
  apm.update(1428);
  CHECK(apm.apm(false) == 56);
  CHECK(apm.apm(true) == 56);
  apm.update(2856);
  CHECK(apm.apm(false) == 14);

  ApmCounter selected;
  selected.update(0);
  selected.add(100, 100);
  selected.update(1428);
  CHECK(selected.apm(false) == 56 && selected.apm(true) == 112);
  selected.reset();
  selected.update(1428);
  CHECK(selected.apm(false) == 0 && selected.apm(true) == 0);
  return finish();
}
