using System;
using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Threading;
using System.Threading.Tasks;
using MediaBrowser.Common.Configuration;
using Microsoft.Extensions.Hosting;
using Microsoft.Extensions.Logging;

namespace Jellyfin.Plugin.CloudBridge;

/// <summary>
/// Automatically starts the standalone Rust `cloud-bridge.exe` Sidecar when Jellyfin starts,
/// inheriting Jellyfin's desktop session so PotPlayer launches visibly with Win32 WM_USER sync,
/// and stops the managed Sidecar cleanly when Jellyfin shuts down.
/// </summary>
public sealed class CloudBridgeLifecycleService : IHostedService, IDisposable
{
    private readonly ILogger<CloudBridgeLifecycleService> _logger;
    private readonly IApplicationPaths _appPaths;
    private Process? _managedProcess;

    public CloudBridgeLifecycleService(
        ILogger<CloudBridgeLifecycleService> logger,
        IApplicationPaths appPaths)
    {
        _logger = logger;
        _appPaths = appPaths;
    }

    public async Task StartAsync(CancellationToken cancellationToken)
    {
        var cfg = Plugin.Instance?.Configuration;
        if (cfg != null && !cfg.AutoStartSidecar)
        {
            _logger.LogInformation("CloudBridge AutoStartSidecar is disabled in plugin configuration.");
            return;
        }

        var bridgeUrl = (cfg?.BridgeUrl ?? "http://127.0.0.1:19800").TrimEnd('/');
        if (await IsBridgeHealthyAsync(bridgeUrl, cancellationToken).ConfigureAwait(false))
        {
            _logger.LogInformation("CloudBridge Sidecar is already running at {BridgeUrl}.", bridgeUrl);
            return;
        }

        var exePath = ResolveSidecarExePath(cfg?.SidecarExePath);
        if (exePath == null)
        {
            _logger.LogWarning("CloudBridge Sidecar executable not found; skipping auto-start.");
            return;
        }

        var dataDir = ResolveSidecarDataDir(cfg?.SidecarDataDir);
        var strmDir = Path.Combine(dataDir, "cloud-library");
        Directory.CreateDirectory(dataDir);
        Directory.CreateDirectory(strmDir);

        var bindAddr = "127.0.0.1:19800";
        if (Uri.TryCreate(bridgeUrl, UriKind.Absolute, out var uri) && uri.Port > 0)
        {
            bindAddr = $"{uri.Host}:{uri.Port}";
        }

        try
        {
            var psi = new ProcessStartInfo
            {
                FileName = exePath,
                WorkingDirectory = dataDir,
                UseShellExecute = false,
                CreateNoWindow = true,
            };
            psi.Environment["CLOUD_BRIDGE_BIND"] = bindAddr;
            psi.Environment["CLOUD_BRIDGE_DATA"] = dataDir;
            psi.Environment["CLOUD_STRM_DIR"] = strmDir;
            psi.Environment["JELLYFIN_URL"] = "http://127.0.0.1:8096";

            _managedProcess = Process.Start(psi);
            if (_managedProcess != null)
            {
                _logger.LogInformation(
                    "CloudBridge Sidecar auto-started by Jellyfin (PID={Pid}, Exe={Exe}, Data={Data}).",
                    _managedProcess.Id,
                    exePath,
                    dataDir);
            }
        }
        catch (Exception ex)
        {
            _logger.LogError(ex, "Failed to auto-start CloudBridge Sidecar from {Exe}.", exePath);
        }
    }

    public Task StopAsync(CancellationToken cancellationToken)
    {
        var cfg = Plugin.Instance?.Configuration;
        if (cfg != null && !cfg.StopSidecarOnShutdown)
        {
            return Task.CompletedTask;
        }

        try
        {
            if (_managedProcess != null && !_managedProcess.HasExited)
            {
                _logger.LogInformation("Stopping managed CloudBridge Sidecar (PID={Pid})...", _managedProcess.Id);
                _managedProcess.Kill(entireProcessTree: true);
            }
        }
        catch (Exception ex)
        {
            _logger.LogWarning(ex, "Error while stopping managed CloudBridge Sidecar.");
        }

        return Task.CompletedTask;
    }

    public void Dispose()
    {
        _managedProcess?.Dispose();
        _managedProcess = null;
    }

    private static async Task<bool> IsBridgeHealthyAsync(string bridgeUrl, CancellationToken ct)
    {
        try
        {
            using var http = new HttpClient { Timeout = TimeSpan.FromMilliseconds(1200) };
            using var resp = await http.GetAsync($"{bridgeUrl}/health", ct).ConfigureAwait(false);
            return resp.IsSuccessStatusCode;
        }
        catch
        {
            return false;
        }
    }

    private string? ResolveSidecarExePath(string? configuredPath)
    {
        if (!string.IsNullOrWhiteSpace(configuredPath) && File.Exists(configuredPath))
        {
            return configuredPath;
        }

        var baseDir = AppContext.BaseDirectory;
        var candidates = new[]
        {
            // Layout: runtime\jellyfin\jellyfin -> runtime\cloud-bridge\cloud-bridge.exe
            Path.GetFullPath(Path.Combine(baseDir, "..", "..", "cloud-bridge", "cloud-bridge.exe")),
            // Layout: runtime\jellyfin -> runtime\cloud-bridge\cloud-bridge.exe
            Path.GetFullPath(Path.Combine(baseDir, "..", "cloud-bridge", "cloud-bridge.exe")),
            Path.Combine(baseDir, "cloud-bridge.exe"),
            Path.Combine(_appPaths.PluginsPath, "CloudBridge", "cloud-bridge.exe"),
        };

        foreach (var cand in candidates)
        {
            if (File.Exists(cand))
            {
                return cand;
            }
        }

        return null;
    }

    private string ResolveSidecarDataDir(string? configuredDir)
    {
        if (!string.IsNullOrWhiteSpace(configuredDir))
        {
            return configuredDir;
        }

        var envDir = Environment.GetEnvironmentVariable("CLOUD_BRIDGE_DATA");
        if (!string.IsNullOrWhiteSpace(envDir))
        {
            return envDir;
        }

        // Walk up from ProgramDataPath & DataPath (in Jellyfin 12.4 DataPath is `<ProgramDataPath>\data`)
        // to find the real `deploy\cloud-bridge-data` directory containing `bridge-config.json`.
        var roots = new[] { _appPaths.ProgramDataPath, _appPaths.DataPath };
        foreach (var start in roots)
        {
            if (string.IsNullOrWhiteSpace(start))
            {
                continue;
            }
            var cur = new DirectoryInfo(start);
            for (var depth = 0; depth < 4 && cur != null; depth++, cur = cur.Parent)
            {
                var cand = Path.Combine(cur.FullName, "cloud-bridge-data");
                if (File.Exists(Path.Combine(cand, "bridge-config.json")))
                {
                    return cand;
                }
            }
        }

        foreach (var start in roots)
        {
            if (string.IsNullOrWhiteSpace(start))
            {
                continue;
            }
            var cur = new DirectoryInfo(start);
            for (var depth = 0; depth < 4 && cur != null; depth++, cur = cur.Parent)
            {
                var cand = Path.Combine(cur.FullName, "cloud-bridge-data");
                if (Directory.Exists(cand))
                {
                    return cand;
                }
            }
        }

        var fallbackParent = Directory.GetParent(_appPaths.ProgramDataPath)?.FullName ?? _appPaths.ProgramDataPath;
        return Path.Combine(fallbackParent, "cloud-bridge-data");
    }
}
