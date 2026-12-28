import Capacitor
import UIKit

/**
 * "Listen on Deezer" in the iOS app: opens the music app through its own scheme, the web page when it is not
 * installed. Only for an app that does not declare its search page to iOS as a universal link: the https link
 * of the others opens them already. The page in the WebView must not be able to open anything else.
 */
@objc(StreamingLauncherPlugin)
public class StreamingLauncherPlugin: CAPPlugin, CAPBridgedPlugin {
    public let identifier = "StreamingLauncherPlugin"
    public let jsName = "StreamingLauncher"
    public let pluginMethods: [CAPPluginMethod] = [
        CAPPluginMethod(name: "open", returnType: CAPPluginReturnPromise)
    ]

    private static let appScheme = "deezer"
    private static let host = "www.deezer.com"

    @objc func open(_ call: CAPPluginCall) {
        guard let url = Self.link(call.getString("url"), scheme: Self.appScheme),
              let fallbackUrl = Self.link(call.getString("fallbackUrl"), scheme: "https") else {
            call.reject("Not a streaming link of Vinyl Keeper")
            return
        }
        DispatchQueue.main.async {
            // Opening fails when no installed app has the scheme
            UIApplication.shared.open(url, options: [:]) { openedApp in
                if openedApp {
                    call.resolve(["opened": "app"])
                    return
                }
                UIApplication.shared.open(fallbackUrl, options: [:]) { openedBrowser in
                    if openedBrowser {
                        call.resolve(["opened": "browser"])
                    } else {
                        call.reject("No app can open this link")
                    }
                }
            }
        }
    }

    private static func link(_ raw: String?, scheme: String) -> URL? {
        guard let raw = raw, let url = URL(string: raw), url.scheme == scheme, url.host == host else { return nil }
        return url
    }
}
