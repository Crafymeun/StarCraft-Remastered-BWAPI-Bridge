import subprocess
import sys
from pathlib import Path

from upstream_root import REPO, requires_upstream


@requires_upstream
def test_type_data_matches_upstream_tables():
    python_root = Path(__file__).resolve().parents[1]
    result = subprocess.run(
        [sys.executable, str(python_root / "tools" / "generate_type_data.py"), str(REPO), "--check"],
        cwd=python_root,
        capture_output=True,
        text=True,
    )
    assert result.returncode == 0, result.stdout + result.stderr


@requires_upstream
def test_check_reports_a_stale_rust_table(tmp_path, monkeypatch, capsys):
    tools = Path(__file__).resolve().parents[1] / "tools"
    monkeypatch.syspath_prepend(str(tools))
    import generate_type_data

    rust = tmp_path / "type_numbers.rs"
    rust.write_text(generate_type_data.RUST_OUTPUT.read_text(encoding="utf-8").replace('("TERRAN_MARINE", 0,', '("TERRAN_MARINE", 1,'), encoding="utf-8")
    monkeypatch.setattr(generate_type_data, "RUST_OUTPUT", rust)
    monkeypatch.setattr(sys, "argv", ["generate_type_data.py", str(REPO), "--check"])
    assert generate_type_data.main() == 1
    assert "type_numbers.rs differs" in capsys.readouterr().out
