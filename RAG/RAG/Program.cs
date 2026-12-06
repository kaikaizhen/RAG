using Library.Extensions;
using Library.Logging;
using Microsoft.EntityFrameworkCore;
using RAG.Extensions;
using RAG.Spaces;
using System;

var builder = WebApplication.CreateBuilder(args);

// 日誌：主控台輸出一行一筆的 JSON（含 level、traceId、spanId），供容器收集器與 Loki 使用
builder.AddLibrarySerilog();

// Add services to the container.

builder.Services.AddControllers();

builder.Services.AddRegister(builder.Environment,builder.Configuration);

builder.Services.AddEndpointsApiExplorer();

var app = builder.Build();
// Configure the HTTP request pipeline.
// 請求日誌必須在例外處理之前（更外層），才記得到最終的狀態碼；否則被轉成 409/404 的例外會被記成 500
app.UseLibraryRequestLogging();
app.UseLibraryExceptionHandling();
app.UseLibraryCors();
app.UseLibraryOpenApi();

app.UseRateLimiter();
app.UseAuthentication();
app.UseAuthorization();
app.UseSpaceContext();

app.MapControllers();

app.Run();

/// <summary>
/// 供整合測試 (WebApplicationFactory) 使用
/// </summary>
public partial class Program { }
