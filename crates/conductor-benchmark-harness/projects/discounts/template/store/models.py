"""Orders of the store."""

from dataclasses import dataclass, field


@dataclass
class Line:
    sku: str
    unit_price_cents: int
    quantity: int


@dataclass
class Order:
    id: str
    lines: list = field(default_factory=list)
    # Other modules keep their own data about an order here.
    extra: dict = field(default_factory=dict)
