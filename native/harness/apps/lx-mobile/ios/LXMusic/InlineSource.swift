import Foundation

// The application's only media input. Script-controlled references can never select a local file.
extension InlineMedia {
    convenience init(url: String, key: Data?, allowHost: @escaping (String) -> Bool,
                     failure: @escaping (String) -> Void) throws {
        let location = try InlineLocation(url, allowHost: allowHost)
        let transport = InlineTransport(location: location, allowHost: allowHost)
        try self.init(input: transport, key: key, failure: failure)
    }
}
