"""Story 22.20: what a live volume costs, BEFORE it is run. Pure arithmetic over one measured prover time (`measure` runs one real payment)."""


def cost(volume_per_epoch, epochs, prove_seconds, parallel=1, overhead_seconds_per_epoch=0.0):
    """Wall-clock of `epochs` epochs of `volume_per_epoch` real payments, each proof `prove_seconds` (measured, one payment), `parallel`
    provers at once (the proofs of one epoch are independent; `parallel` is bounded by cores / threads per prove).
    Returns dict(payments, seconds, hours). Reusing one proof for many payments is never counted: every payment is its own proof."""
    if volume_per_epoch < 1 or epochs < 1 or prove_seconds <= 0 or parallel < 1:
        raise ValueError("volume, epochs, prove_seconds and parallel must be positive")
    payments = volume_per_epoch * epochs
    secs = payments * prove_seconds / parallel + overhead_seconds_per_epoch * epochs
    return dict(volume_per_epoch=volume_per_epoch, epochs=epochs, payments=payments, prove_seconds=prove_seconds,
                parallel=parallel, seconds=secs, hours=secs / 3600.0)


def plan(prove_seconds, parallel=1, epochs=6, budget_hours=4.0, volumes=(100, 1000, 10000)):
    """For each volume: its cost and whether the TOTAL of every volume run so far fits `budget_hours` (cumulative, in the order given)."""
    rows, used = [], 0.0
    for v in volumes:
        c = cost(v, epochs, prove_seconds, parallel)
        c["fits_budget_cumulative"] = used + c["hours"] <= budget_hours
        if c["fits_budget_cumulative"]:
            used += c["hours"]
        c["cumulative_hours_if_run"] = used
        rows.append(c)
    return dict(budget_hours=budget_hours, rows=rows)
