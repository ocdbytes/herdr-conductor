"""Exchange rates."""

from fx.cache import TtlCache


class RateService:
    def __init__(self, fetch, clock):
        self._fetch = fetch
        self._cache = TtlCache(60, clock)

    def rate(self, currency):
        rate = self._cache.get(currency)
        if rate is None:
            rate = self._fetch(currency)
            self._cache.set(currency, rate)
        return rate
