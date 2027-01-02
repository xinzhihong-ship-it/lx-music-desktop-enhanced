// Tests only. Never include this file in the LX app target. In a separate simulator test
// target it replaces InlineSource.swift and reads ONE bundled film. No network or script paths.
import Foundation

final class InlineFixture: InlineInput {
    let queue = DispatchQueue(label: "lx.tests.fixture")
    let lifetime = InlineStop()
    private let file: FileHandle
    private let length: Int64
    private let allowed: () -> Bool
    private var demand = false
    private(set) var reads = 0, bytes = 0, largest = 0
    private(set) var closed = false
    var authorized: Bool { !lifetime.isStopped && allowed() }

    init(_ url: URL, allowed: @escaping () -> Bool) throws {
        file = try FileHandle(forReadingFrom: url)
        length = Int64(try file.seekToEnd())
        self.allowed = allowed
    }

    func setDemand(_ value: Bool) { demand = value }

    func read(offset: Int64, count: Int, completion: @escaping InlineMediaReply) throws -> InlineMediaCancel {
        dispatchPrecondition(condition: .onQueue(queue))
        guard authorized, demand, !closed else { throw InlineMediaError.cancelled }
        guard count > 0, count <= maximumReadLength, offset >= 0, offset < length else {
            throw InlineMediaError.rangeUnsupported
        }
        let ticket = InlineStop()
        queue.asyncAfter(deadline: .now() + .milliseconds(15)) { [weak self] in
            guard let self, !ticket.isStopped, !self.lifetime.isStopped, self.demand else { return }
            guard self.authorized else { return completion(.failure(.domainDenied)) }
            do {
                try self.file.seek(toOffset: UInt64(offset))
                let data = try self.file.read(upToCount: count) ?? Data()
                self.reads += 1
                self.bytes += data.count
                self.largest = max(self.largest, data.count)
                if !ticket.isStopped && !self.lifetime.isStopped {
                    completion(.success(InlineMediaBlock(data: data, totalLength: self.length)))
                }
            } catch { completion(.failure(.badSource)) }
        }
        return { ticket.stop() }
    }

    func shutdown() {
        lifetime.stop()
        demand = false
        try? file.close()
        closed = true
        print("LX fixture closed reads=\(reads) bytes=\(bytes) maximum=\(largest)")
    }
}

#if targetEnvironment(simulator)
extension InlineMedia {
    convenience init(url: String, key: Data?, allowHost: @escaping (String) -> Bool,
                     failure: @escaping (String) -> Void) throws {
        let location = try InlineLocation(url, allowHost: allowHost)
        guard key == nil, let film = Bundle.main.url(forResource: "fixture", withExtension: "mp4")
        else { throw InlineMediaError.badSource }
        let input = try InlineFixture(film, allowed: { allowHost(location.host) })
        try self.init(input: input, key: nil, failure: failure)
    }
}
#endif
