using MediaBrowser.Controller;
using MediaBrowser.Controller.Plugins;
using Microsoft.Extensions.DependencyInjection;

namespace Jellyfin.Plugin.CloudBridge;

/// <summary>
/// Registers `CloudBridgeLifecycleService` with Jellyfin's DI container so opening Jellyfin
/// automatically starts `cloud-bridge.exe` and closing Jellyfin stops it cleanly.
/// </summary>
public sealed class PluginServiceRegistrator : IPluginServiceRegistrator
{
    public void RegisterServices(IServiceCollection serviceCollection, IServerApplicationHost applicationHost)
    {
        serviceCollection.AddHostedService<CloudBridgeLifecycleService>();
    }
}
