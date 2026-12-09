"""Handlers of the HTTP API. A handler returns (status, body)."""

from store import discounts, pricing, repo


def error(status, code, message):
    return status, {"error": {"code": code, "message": message}}


def get_order(order_id):
    try:
        order = repo.get(order_id)
    except KeyError:
        return error(404, "not_found", f"no order {order_id}")
    return 200, {"id": order.id, "total_cents": pricing.total_cents(order)}


def apply_code(order_id, code):
    try:
        order = repo.get(order_id)
    except KeyError:
        return error(404, "not_found", f"no order {order_id}")
    try:
        discounts.apply(order, code)
    except discounts.UnknownCode:
        return error(422, "invalid_code", f"no code {code}")
    return 200, {"id": order.id, "total_cents": pricing.total_cents(order)}
