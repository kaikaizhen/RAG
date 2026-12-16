"""W3C Trace Context：進來的 traceparent 要接上，離開時 span 屬於同一條 trace。"""
import pytest
from opentelemetry.trace import SpanKind
from fastapi import FastAPI
from fastapi.testclient import TestClient
from opentelemetry.sdk.trace.export import SimpleSpanProcessor
from opentelemetry.sdk.trace.export.in_memory_span_exporter import InMemorySpanExporter

import telemetry

TRACE_ID = "0af7651916cd43dd8448eb211c80319c"
PARENT_SPAN_ID = "b7ad6b7169203331"


@pytest.fixture()
def traced():
    exporter = InMemorySpanExporter()
    provider = telemetry.build_provider(SimpleSpanProcessor(exporter))
    app = FastAPI()

    @app.get("/work")
    def work():
        return {"trace_id": telemetry.trace_id_of_current_span()}

    @app.get("/")
    def root():
        return {"ok": True}

    telemetry.setup_tracing(app, provider)
    yield TestClient(app), exporter
    from opentelemetry.instrumentation.fastapi import FastAPIInstrumentor
    from opentelemetry.instrumentation.requests import RequestsInstrumentor
    FastAPIInstrumentor.uninstrument_app(app)
    RequestsInstrumentor().uninstrument()


def test_incoming_traceparent_becomes_the_parent_of_the_request_span(traced):
    client, exporter = traced
    response = client.get("/work", headers={"traceparent": f"00-{TRACE_ID}-{PARENT_SPAN_ID}-01"})
    assert response.json()["trace_id"] == TRACE_ID
    spans = [s for s in exporter.get_finished_spans() if s.kind == SpanKind.SERVER]
    assert spans, [s.name for s in exporter.get_finished_spans()]
    server = spans[0]
    assert format(server.context.trace_id, "032x") == TRACE_ID
    assert format(server.parent.span_id, "016x") == PARENT_SPAN_ID


def test_upstream_not_sampled_means_no_spans_are_recorded(traced):
    client, exporter = traced
    client.get("/work", headers={"traceparent": f"00-{TRACE_ID}-{PARENT_SPAN_ID}-00"})
    assert exporter.get_finished_spans() == ()


def test_requests_without_traceparent_start_a_new_trace(traced):
    client, exporter = traced
    trace_id = client.get("/work").json()["trace_id"]
    assert trace_id and trace_id != TRACE_ID


def test_the_health_page_is_not_traced(traced):
    client, exporter = traced
    client.get("/")
    assert exporter.get_finished_spans() == ()


def test_tracing_can_be_disabled_with_the_standard_variable(monkeypatch):
    monkeypatch.setenv("OTEL_SDK_DISABLED", "true")
    assert telemetry.setup_tracing(FastAPI()) is None
