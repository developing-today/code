#!/usr/bin/env python3
"""OpenTelemetry Collector memory_limiter pipeline lint (#26500).

``validate_config`` takes a parsed Collector config mapping and
returns ``(errors, warnings)``:

* ``memory_limiter`` (or a named ``memory_limiter/<name>``
  instance) must be the FIRST processor in every pipeline --
  anywhere else, earlier processors allocate before the limiter
  can refuse data, which is exactly the OOM it exists to prevent.
  A pipeline with no memory_limiter at all is an error too, as
  is listing it twice.
* Each used instance must define a limit (``limit_mib`` or
  ``limit_percentage``) and a spike buffer of at least 20% of
  that limit (``spike_limit_mib`` / ``spike_limit_percentage``);
  a smaller (or absent) spike buffer means the limiter only
  starts refusing once the process is already at the limit.
  ``check_interval`` should be set so refusal is timely.
* Refused data must be observable: if ``alert_rules`` are
  supplied, at least one must reference the
  ``otelcol_processor_refused_*`` metrics; if none are supplied,
  that is a warning (the rules may live outside this config).
"""

MIN_SPIKE_FRACTION = 0.20


def _is_memory_limiter(name):
    name = str(name)
    return name == "memory_limiter" or name.startswith("memory_limiter/")


def _check_instance(name, definition, errors, warnings):
    definition = dict(definition or {})
    limit_mib = definition.get("limit_mib")
    spike_mib = definition.get("spike_limit_mib")
    limit_pct = definition.get("limit_percentage")
    spike_pct = definition.get("spike_limit_percentage")
    if limit_mib is None and limit_pct is None:
        errors.append(f"{name}: no limit_mib/limit_percentage; limiter cannot refuse")
    if limit_mib is not None and limit_pct is not None:
        errors.append(
            f"{name}: both limit_mib and limit_percentage set; exactly one "
            "limit form is allowed (#25576)"
        )
    if (
        spike_mib is not None
        and limit_mib is not None
        and float(spike_mib) >= float(limit_mib)
    ):
        errors.append(
            f"{name}: spike_limit_mib {spike_mib} must be < limit_mib {limit_mib}"
        )
    if (
        spike_pct is not None
        and limit_pct is not None
        and float(spike_pct) >= float(limit_pct)
    ):
        errors.append(
            f"{name}: spike_limit_percentage {spike_pct} must be < "
            f"limit_percentage {limit_pct}"
        )
    if limit_mib is not None:
        if spike_mib is None:
            errors.append(f"{name}: no spike_limit_mib buffer")
        elif float(spike_mib) < MIN_SPIKE_FRACTION * float(limit_mib):
            errors.append(
                f"{name}: spike_limit_mib {spike_mib} is under 20% of "
                f"limit_mib {limit_mib}"
            )
    if limit_pct is not None:
        if spike_pct is None:
            errors.append(f"{name}: no spike_limit_percentage buffer")
        elif float(spike_pct) < MIN_SPIKE_FRACTION * float(limit_pct):
            errors.append(
                f"{name}: spike_limit_percentage {spike_pct} is under "
                f"20% of limit_percentage {limit_pct}"
            )
    interval = definition.get("check_interval")
    if interval is None or interval == "":
        warnings.append(f"{name}: check_interval unset; refusal may lag")
    elif str(interval).strip() in ("0", "0s", "0ms", "0.0s") or (
        isinstance(interval, (int, float)) and interval <= 0
    ):
        errors.append(
            f"{name}: check_interval {interval!r} rejected; a zero interval "
            "never checks (#25576)"
        )


def validate_config(config):
    errors = []
    warnings = []
    config = dict(config or {})
    processors = dict(config.get("processors") or {})
    pipelines = dict((config.get("service") or {}).get("pipelines") or {})
    if not pipelines:
        errors.append("no service.pipelines defined")

    used = set()
    for pipeline_name, pipeline in sorted(pipelines.items()):
        chain = [str(p) for p in (pipeline or {}).get("processors") or []]
        limiters = [p for p in chain if _is_memory_limiter(p)]
        used.update(limiters)
        if not limiters:
            errors.append(f"pipeline {pipeline_name}: no memory_limiter processor")
        elif len(limiters) > 1:
            errors.append(
                f"pipeline {pipeline_name}: memory_limiter listed {len(limiters)} times"
            )
        elif chain[0] != limiters[0]:
            errors.append(
                f"pipeline {pipeline_name}: {limiters[0]} must be first, "
                f"found after {chain[: chain.index(limiters[0])]}"
            )

    for name in sorted(used):
        if name not in processors:
            errors.append(f"{name}: used in a pipeline but not defined")
        else:
            _check_instance(name, processors[name], errors, warnings)
    for name in sorted(processors):
        if _is_memory_limiter(name) and name not in used:
            warnings.append(f"{name}: defined but used by no pipeline")

    alert_rules = config.get("alert_rules")
    if alert_rules is None:
        warnings.append(
            "no alert_rules supplied; wire otelcol_processor_refused_* "
            "alerts so refused data is visible"
        )
    elif not any("otelcol_processor_refused" in str(rule) for rule in alert_rules):
        errors.append(
            "alert_rules supplied but none references otelcol_processor_refused_*"
        )
    return errors, warnings


def _self_check():
    config = {
        "processors": {
            "memory_limiter": {
                "check_interval": "1s",
                "limit_mib": 1500,
                "spike_limit_mib": 300,
            }
        },
        "service": {"pipelines": {"traces": {"processors": ["memory_limiter"]}}},
        "alert_rules": ["otelcol_processor_refused_spans > 0"],
    }
    errors, warnings = validate_config(config)
    assert errors == [] and warnings == [], (errors, warnings)
    print("otel_memory_limiter_lint self-check OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(_self_check())
