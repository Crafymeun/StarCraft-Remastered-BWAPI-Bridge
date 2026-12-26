"""The launcher for BWAPI 4.4 bots: `python -m bwrapi_bwapi.launcher` from a shell, or `run_product` on a `ProductConfig` from Python."""

from .model import ProductConfig, client_product, load_products, product_from_module
from .process import run_product, running_games

__all__ = ["ProductConfig", "client_product", "load_products", "product_from_module", "run_product", "running_games"]
