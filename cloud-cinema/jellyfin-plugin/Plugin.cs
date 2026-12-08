using System;
using System.Collections.Generic;
using Jellyfin.Plugin.CloudBridge.Configuration;
using MediaBrowser.Common.Configuration;
using MediaBrowser.Common.Plugins;
using MediaBrowser.Model.Plugins;
using MediaBrowser.Model.Serialization;

namespace Jellyfin.Plugin.CloudBridge;

/// <summary>
/// Thin MIT companion plugin for stock Jellyfin (Scheme 2A).
/// Connects Jellyfin's Dashboard to the standalone Rust CloudBridge Sidecar (`http://127.0.0.1:19800`).
/// </summary>
public class Plugin : BasePlugin<PluginConfiguration>, IHasWebPages
{
    public static Plugin? Instance { get; private set; }

    public Plugin(IApplicationPaths applicationPaths, IXmlSerializer xmlSerializer)
        : base(applicationPaths, xmlSerializer)
    {
        Instance = this;
    }

    public override string Name => "CloudBridge";

    public override Guid Id => Guid.Parse("7f4c9a2e-3b8d-4e5a-9c61-2d8f0b3a41e9");

    public override string Description =>
        "MIT companion plugin connecting Jellyfin to CloudBridge Sidecar (Quark/115/OpenList/WebDAV direct streaming, episode tags, and selectable 5-player frameworks).";

    public IEnumerable<PluginPageInfo> GetPages()
    {
        return new[]
        {
            new PluginPageInfo
            {
                Name = Name,
                EmbeddedResourcePath = $"{GetType().Namespace}.Configuration.configPage.html"
            }
        };
    }
}
