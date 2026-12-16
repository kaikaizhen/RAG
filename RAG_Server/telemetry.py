"""OpenTelemetry 追蹤（W3C Trace Context）。

rag-api（Rust）呼叫本服務時會帶 `traceparent`；這裡讓每個請求的 span 接在它底下，
Grafana / Tempo 才看得到 rag-api → rag-ai → Ollama 的一條完整 trace。

設定用標準的 OTel 環境變數（不另外發明名稱）：
- `OTEL_SDK_DISABLED=true`：完全不啟用。
- `OTEL_EXPORTER_OTLP_ENDPOINT`（或 `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`）：OTLP/HTTP 位址；沒設定時仍產生 span 與 trace id，只是不匯出。
- `OTEL_SERVICE_NAME`：預設 `rag-ai`。
- `OTEL_TRACES_SAMPLER`：預設 `parentbased_always_on`，也就是上游說取樣就取樣。
"""
import os
from typing import Optional

from opentelemetry import trace
from opentelemetry.exporter.otlp.proto.http.trace_exporter import OTLPSpanExporter
from opentelemetry.instrumentation.fastapi import FastAPIInstrumentor
from opentelemetry.instrumentation.requests import RequestsInstrumentor
from opentelemetry.sdk.resources import Resource
from opentelemetry.sdk.trace import TracerProvider
from opentelemetry.sdk.trace.export import BatchSpanProcessor, SpanProcessor

# 首頁 `/`（健康檢查）不產生 trace；可能掛在 /ai/ 前綴底下
HEALTH_URL_PATTERN = r"^https?://[^/]+(/ai)?/?$"


def tracing_disabled() -> bool:
    return os.getenv("OTEL_SDK_DISABLED", "").strip().lower() == "true"


def build_provider(extra_processor: Optional[SpanProcessor] = None) -> TracerProvider:
    """建立 provider；有設定 OTLP 位址才加匯出。`extra_processor` 給測試掛記憶體匯出用。"""
    provider = TracerProvider(resource=Resource.create({"service.name": "rag-ai"}))
    if os.getenv("OTEL_EXPORTER_OTLP_ENDPOINT") or os.getenv("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT"):
        provider.add_span_processor(BatchSpanProcessor(OTLPSpanExporter()))
    if extra_processor is not None:
        provider.add_span_processor(extra_processor)
    return provider


def setup_tracing(app, provider: Optional[TracerProvider] = None) -> Optional[TracerProvider]:
    """把 FastAPI 請求與對外的 requests 呼叫（Ollama）納入 trace。回傳實際使用的 provider。"""
    if tracing_disabled():
        return None
    provider = provider or build_provider()
    FastAPIInstrumentor.instrument_app(app, tracer_provider=provider, excluded_urls=HEALTH_URL_PATTERN)
    RequestsInstrumentor().instrument(tracer_provider=provider)
    return provider


def trace_id_of_current_span() -> Optional[str]:
    ctx = trace.get_current_span().get_span_context()
    return format(ctx.trace_id, "032x") if ctx.is_valid else None
