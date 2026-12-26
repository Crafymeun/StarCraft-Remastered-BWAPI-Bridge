import copy
import json
import pickle
import random
import subprocess

import pytest

from bwrapi_bwapi import global_game
from bwrapi_bwapi.api_namespaces import Positions, TilePositions, WalkPositions
from bwrapi_bwapi.position import (
    Point, Position, TilePosition, WalkPosition,
)
from upstream_root import SOURCE, cpp_compiler, requires_upstream


class _Game:
    _retired = False

    def __init__(self, width, height): self.width, self.height = width, height
    def mapWidth(self): return self.width
    def mapHeight(self): return self.height


pytestmark = pytest.mark.usefixtures("unbound_global")


@pytest.mark.parametrize("cls,scale", [(Point, 1), (Position, 1), (WalkPosition, 8), (TilePosition, 32)])
def test_named_int_point_defaults_mutability_and_owned_copies(cls, scale):
    point = cls()
    assert (point.x, point.y) == (0, 0)
    point.x, point.y = 5.7, -8.2
    assert (point.x, point.y) == (5, -8)
    assert str(point) == "(5,-8)"
    for copied in (cls(point), copy.copy(point), copy.deepcopy(point)):
        assert copied is not point and copied == point
        copied.x = 99
        assert point.x == 5
    assert list(cls.list([point])) == [point]
    with pytest.raises(TypeError): hash(point)


@pytest.mark.parametrize("cls,namespace,scale", [(Position, Positions, 1), (WalkPosition, WalkPositions, 8), (TilePosition, TilePositions, 32)])
def test_constants_const_value_copies_and_zero_divisor(cls, namespace, scale):
    expected = {"Invalid": (32000 // scale, 32000 // scale),
                "None": (32000 // scale, 32032 // scale),
                "Unknown": (32000 // scale, 32064 // scale), "Origin": (0, 0)}
    for name, coordinates in expected.items():
        constant = getattr(namespace, name)
        assert isinstance(constant, cls) and (constant.x, constant.y) == coordinates
        assert hash(constant) == hash(coordinates)
        with pytest.raises(AttributeError): constant.x = 2
        with pytest.raises(AttributeError): constant.makeValid()
        with pytest.raises(AttributeError): constant.__iadd__(cls(1, 1))
        copied = cls(constant)
        copied.x = 3
        assert constant.x == coordinates[0]
    for result in (cls(-13, 17) / 0, cls(-13, 17) % 0):
        assert result == namespace.Invalid
    assert namespace.None_ is getattr(namespace, "None")


@pytest.mark.parametrize("source_class", [Position, WalkPosition, TilePosition])
@pytest.mark.parametrize("destination_class", [Position, WalkPosition, TilePosition])
def test_explicit_scale_conversion_and_cpp_negative_truncation(source_class, destination_class):
    source = source_class(-33, 63)
    from_scale, to_scale = source._scale, destination_class._scale
    if from_scale > to_scale:
        expected = (-33 * (from_scale // to_scale), 63 * (from_scale // to_scale))
    else:
        ratio = to_scale // from_scale
        expected = (-(33 // ratio), 63 // ratio)
    result = destination_class(source)
    assert (result.x, result.y) == expected
    assert (source.x, source.y) == (-33, 63)


@pytest.mark.parametrize("cls,scale", [(Position, 1), (WalkPosition, 8), (TilePosition, 32)])
def test_validity_bounds_inplace_references_and_unknown(cls, scale):
    maximum = 8192 // scale - 1
    assert bool(cls(maximum, maximum))
    assert not bool(cls(maximum + 1, 0)) and not bool(cls(-1, 0))
    point = cls(-4, maximum + 10)
    assert point.makeValid() is point and point == cls(0, maximum)
    global_game._set_current_game(_Game(8, 4))
    assert point.makeValid() is point and point == cls(0, 128 // scale - 1)
    assert not cls(256 // scale, 0).isValid()
    class Unknown(_Game):
        def mapWidth(self): return 0
    global_game._set_current_game(Unknown(8, 4))
    assert cls(-1, 0).isValid() is False
    assert cls(0, 0).isValid() is False


def test_lexicographic_point_operators_and_cpp_remainder_signs():
    assert Position(1, 9) < Position(2, -9)
    assert Position(1, 2) < Position(1, 3)
    assert Position(-13, 17) / -5 == Position(2, -3)
    assert Position(-13, 17) % -5 == Position(-3, 2)
    point = Position(3, 9)
    assert point.setMax(2, 12) is point and point == Position(2, 9)
    assert point.setMin(Position(4, 8)) is point and point == Position(4, 9)
    assert point.setMax(Position(10, 2)) is point and point == Position(4, 2)
    assert point.setMin(0, 7) is point and point == Position(4, 7)
    for name, argument in (("__iadd__", Position(1, 1)), ("__isub__", Position(1, 1)),
                           ("__imul__", 2), ("__itruediv__", 2), ("__imod__", 3),
                           ("__ior__", 1), ("__iand__", 7), ("__ixor__", 2)):
        assert getattr(point, name)(argument) is point
    with pytest.raises(TypeError): Position(1, 2) + TilePosition(1, 2)


def test_defined_i32_range_does_not_fabricate_signed_overflow():
    with pytest.raises(OverflowError): Position(1 << 31, 0)
    with pytest.raises(OverflowError): Position((1 << 31) - 1, 0) + Position(1, 0)
    with pytest.raises(OverflowError): Position(-(1 << 31), 0) / -1
    with pytest.raises(OverflowError): Position(-(1 << 31), 0) % -1
    with pytest.raises(OverflowError): Position(-(1 << 31), 0).getApproxDistance(Position(0, 0))
    with pytest.raises(ValueError): Position(float("nan"), 0)


_ORACLE = r'''
#include <BWAPI/Position.h>
#include <BWAPI/Game.h>
#include <iomanip>
#include <iostream>
#include <sstream>
namespace BWAPI { Game* BroodwarPtr=nullptr; Game* Broodwar=nullptr; }
template<class P> void out(const P& p) { std::cout << '[' << p.x << ',' << p.y << ']'; }
template<int S> void row(int x,int y,int u,int v,int k,int width,int height) {
  using P=BWAPI::Point<int,S>;
  BWAPI::Game game{width,height};
  BWAPI::BroodwarPtr=BWAPI::Broodwar=width<0?nullptr:&game;
  P a{x,y}, b{u,v}, c;
  std::cout << std::setprecision(17) << '{';
  std::cout << "\"default\":"; out(c);
  std::cout << ",\"sum\":"; out(a+b);
  std::cout << ",\"difference\":"; out(a-b);
  std::cout << ",\"product\":"; out(a*k);
  std::cout << ",\"quotient\":"; out(a/k);
  std::cout << ",\"remainder\":"; out(a%k);
  std::cout << ",\"or\":"; out(a|k);
  std::cout << ",\"and\":"; out(a&k);
  std::cout << ",\"xor\":"; out(a^k);
  std::cout << ",\"comparison\":[" << (a==b) << ',' << (a!=b) << ',' << (a<b) << ']';
  std::cout << ",\"valid\":" << a.isValid();
  c=a; c.makeValid(); std::cout << ",\"clamped\":"; out(c);
  std::cout << ",\"distance\":" << a.getDistance(b);
  std::cout << ",\"length\":" << a.getLength();
  std::cout << ",\"approx\":" << a.getApproxDistance(b);
  c=a; c.setMin(u,v); std::cout << ",\"min_pair\":"; out(c);
  c=a; c.setMax(u,v); std::cout << ",\"max_pair\":"; out(c);
  c=a; c.setMin(b); std::cout << ",\"min_point\":"; out(c);
  c=a; c.setMax(b); std::cout << ",\"max_point\":"; out(c);
  c=a; bool refs=(&(c+=b)==&c); refs=refs&&(&(c-=b)==&c);
  refs=refs&&(&(c*=k)==&c); c=a; refs=refs&&(&(c/=k)==&c);
  c=a; refs=refs&&(&(c%=k)==&c); c=a; refs=refs&&(&(c|=k)==&c);
  refs=refs&&(&(c&=k)==&c); refs=refs&&(&(c^=k)==&c);
  std::cout << ",\"references\":" << refs;
  std::cout << ",\"pixel\":"; out(BWAPI::Position(a));
  std::cout << ",\"walk\":"; out(BWAPI::WalkPosition(a));
  std::cout << ",\"tile\":"; out(BWAPI::TilePosition(a));
  std::cout << ",\"float_cast\":"; out(P(BWAPI::Point<double,S>{5.7,-8.2}));
  std::ostringstream stream; stream << a;
  std::cout << ",\"stream\":\"" << stream.str() << "\"}\n";
}
int main() {
  int scale,x,y,u,v,k,w,h;
  while(std::cin>>scale>>x>>y>>u>>v>>k>>w>>h) {
    if(scale==1) row<1>(x,y,u,v,k,w,h);
    else if(scale==8) row<8>(x,y,u,v,k,w,h);
    else row<32>(x,y,u,v,k,w,h);
  }
}
'''


def _run_oracle(tmp_path, inputs):
    compiler = cpp_compiler()
    stub_dir = tmp_path / "include/BWAPI"
    stub_dir.mkdir(parents=True)
    (stub_dir / "Game.h").write_text(
        "#pragma once\nnamespace BWAPI { struct Game { int width,height; int mapWidth()const{return width;} int mapHeight()const{return height;} }; extern Game* BroodwarPtr; extern Game* Broodwar; }\n"
    )
    main = tmp_path / "point-oracle.cpp"
    main.write_text(_ORACLE)
    executable = tmp_path / "point-oracle"
    command = [compiler, "-std=c++17", "-O0", "-Wno-unknown-pragmas",
               f"-I{tmp_path / 'include'}", f"-I{SOURCE / 'include'}",
               str(main), str(SOURCE / "BWAPILIB" / "Source" / "Position.cpp"), "-o", str(executable)]
    compiled = subprocess.run(command, capture_output=True, text=True, timeout=60)
    assert compiled.returncode == 0, compiled.stdout + compiled.stderr
    output = subprocess.run([str(executable)], input=inputs, capture_output=True, text=True, timeout=30)
    assert output.returncode == 0, output.stderr
    return [json.loads(line) for line in output.stdout.splitlines()]


@requires_upstream
def test_independent_pinned_cpp_oracle_named_point_matrix(tmp_path):
    generator = random.Random(105)
    cases = []
    for scale in (1, 8, 32):
        for values in ((-33,63,7,-9,-5), (0,0,0,0,0), (32000,32032,3,4,1),
                       (31,32,31,33,2), (-17,-13,-17,-13,0)):
            for bounds in ((-1,-1), (8,4)):
                cases.append((scale, *values, *bounds))
        for _ in range(100):
            cases.append((scale, *(generator.randint(-1000,1000) for _ in range(4)),
                          generator.randint(-7,7), generator.randint(1,256), generator.randint(1,256)))
    rows = _run_oracle(tmp_path, "".join(" ".join(map(str, case)) + "\n" for case in cases))
    assert len(rows) == len(cases) == 330
    classes = {1: Position, 8: WalkPosition, 32: TilePosition}
    for case, expected in zip(cases, rows, strict=True):
        scale,x,y,u,v,k,width,height = case
        cls = classes[scale]
        global_game._set_current_game(None if width < 0 else _Game(width,height))
        a,b = cls(x,y),cls(u,v)
        reference_results = []
        for method, argument in (("__iadd__",b), ("__isub__",b), ("__imul__",k),
                                 ("__itruediv__",k), ("__imod__",k), ("__ior__",k),
                                 ("__iand__",k), ("__ixor__",k)):
            owned = cls(a)
            reference_results.append(getattr(owned, method)(argument) is owned)
        actual = {
            "default": [cls().x,cls().y],
            "sum": a+b, "difference": a-b, "product": a*k, "quotient": a/k,
            "remainder": a%k, "or": a|k, "and": a&k, "xor": a^k,
            "comparison": [int(a==b), int(a!=b), int(a<b)], "valid": int(a.isValid()),
            "clamped": cls(a).makeValid(), "distance": a.getDistance(b), "length": a.getLength(),
            "approx": a.getApproxDistance(b), "min_pair": cls(a).setMin(u,v),
            "max_pair": cls(a).setMax(u,v), "min_point": cls(a).setMin(b),
            "max_point": cls(a).setMax(b), "references": int(all(reference_results)),
            "pixel": Position(a), "walk": WalkPosition(a), "tile": TilePosition(a),
            "float_cast": cls(5.7,-8.2), "stream": str(a),
        }
        for name,value in actual.items():
            if hasattr(value, "x"):
                value = [value.x,value.y]
            if name in ("distance","length"):
                assert value == pytest.approx(expected[name], rel=1e-14), (case,name,value,expected[name])
            else:
                assert value == expected[name], (case,name,value,expected[name])


@pytest.mark.parametrize("point", [Position(3, -4), TilePosition(1, 2), WalkPosition(5, 6), Positions.Invalid])
def test_points_pickle_as_mutable_copies(point):
    restored = pickle.loads(pickle.dumps(point))
    assert type(restored) is type(point) and restored == point
    restored.x += 1
