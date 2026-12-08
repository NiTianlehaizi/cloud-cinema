using MediaBrowser.Model.Plugins;

namespace Jellyfin.Plugin.CloudBridge.Configuration;

public class PluginConfiguration : BasePluginConfiguration
{
    public string BridgeUrl { get; set; } = "http://127.0.0.1:19800";
    public string DefaultPlayerFramework { get; set; } = "pot_player";
    public bool EnableEpisodeTagsEnhancer { get; set; } = true;
    public bool AutoStartSidecar { get; set; } = true;
    public bool StopSidecarOnShutdown { get; set; } = true;
    public string SidecarExePath { get; set; } = string.Empty;
    public string SidecarDataDir { get; set; } = string.Empty;
}
