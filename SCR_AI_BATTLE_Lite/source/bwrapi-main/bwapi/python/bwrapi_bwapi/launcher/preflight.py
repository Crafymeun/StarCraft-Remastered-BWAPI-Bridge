from __future__ import annotations

import subprocess
from dataclasses import dataclass

from .model import LauncherConfigError, ProductConfig

# What the loaders print before they exit with a code (bwapi/loader/common/module_check.h).
LOADER_ERROR_PREFIX = "bwrapi-loader error "
STATUS_DLL_NOT_FOUND = 0xC0000135


@dataclass(frozen=True)
class PreflightResult:
    """The checks of one product, each `{"ok", "code", "reason"}`; `ok` is True when all passed."""
    product_id: str | None
    ok: bool
    checks: tuple[dict[str, object], ...]

    def to_dict(self) -> dict[str, object]:
        """The result as a JSON-ready dict."""
        return {"product_id": self.product_id, "ok": self.ok, "checks": list(self.checks)}


    def failed(self, code: str) -> tuple[dict[str, object], ...]:
        """The failed checks of one `code`: `bundle` for the launcher's own files, `module` for the bot's."""
        return tuple(item for item in self.checks if not item["ok"] and item["code"] == code)


class PreflightError(LauncherConfigError):
    """A product failed its checks; the message is the first failed reason and `result` holds all checks."""
    def __init__(self, result: PreflightResult):
        self.result = result
        super().__init__(str(next(item["reason"] for item in result.checks if not item["ok"])))


def inspect_product(product: ProductConfig, *, modules: bool = False) -> PreflightResult:
    """Checks that the launcher's files and the bot's exist (`bundle` and `module` checks) and, with `modules`, that the loader accepts the module DLLs."""
    checks: list[dict[str, object]] = [{"ok": False, "code": "bundle", "reason": reason} for reason in product.bundle_diagnostics()]
    if not checks:
        checks.append({"ok": True, "code": "bundle", "reason": "required files found"})
    checks += [{"ok": False, "code": "module", "reason": reason} for reason in product.module_diagnostics()]
    if modules and all(item["ok"] for item in checks):
        checks.extend(check_modules(product))
    return PreflightResult(product.product_id, all(bool(item["ok"]) for item in checks), tuple(checks))


def loader_failure_text(code: int, output: str) -> str:
    """The reason a loader failed: its own error lines when it printed any, else a sentence built from its exit `code` and the tail of its `output`."""
    lines = output.splitlines()
    for index, line in enumerate(lines):
        if line.startswith(LOADER_ERROR_PREFIX):
            return "\n".join(lines[index:]).strip()
    code &= 0xFFFFFFFF
    if code == STATUS_DLL_NOT_FOUND:
        return "the loader could not start: a DLL it needs is missing from this PC (status 0xC0000135)"
    tail = "\n".join(lines[-5:]).strip()
    return f"the loader exited with code {code}" + (f":\n{tail}" if tail else "")


def check_modules(product: ProductConfig) -> list[dict[str, object]]:
    """Runs the product's loader in check mode on its module DLLs; no checks for a product without a loader."""
    if product.loader is None or not product.module_arguments():
        return []
    command = [str(product.loader), *product.module_arguments(), "--check"]
    try:
        completed = subprocess.run(command, cwd=product.directory, capture_output=True, timeout=120, check=False)
    except (OSError, subprocess.TimeoutExpired) as exc:
        return [{"ok": False, "code": "module", "reason": f"cannot run the loader {product.loader}: {exc}"}]
    output = (completed.stdout + b"\n" + completed.stderr).decode("utf-8", "replace")
    if completed.returncode == 0:
        return [{"ok": True, "code": "module", "reason": (output.strip().splitlines() or ["the loader accepts the modules"])[0]}]
    return [{"ok": False, "code": "module", "reason": loader_failure_text(completed.returncode, output),
             "exit_code": completed.returncode}]
