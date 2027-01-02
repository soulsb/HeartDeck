import CoreBluetooth
import Foundation

enum SensorState: String {
    case off, looking, connected, noContact, lost, bluetoothOff, noPermission
}

struct Found: Identifiable, Equatable {
    let id: UUID
    let name: String
}

/// Bluetooth sensors: finds them and stays connected to one. Works while the app is in the background.
@MainActor
final class Strap: NSObject {
    var onState: (SensorState) -> Void = { _ in }
    var onHeart: (Heart) -> Void = { _ in }
    var onBattery: (Int) -> Void = { _ in }
    var onFound: ([Found]) -> Void = { _ in }

    private let service = CBUUID(string: "180D")
    private let rate = CBUUID(string: "2A37")
    private let batteryService = CBUUID(string: "180F")
    private let battery = CBUUID(string: "2A19")

    /// Made at the first need, because that is when iOS asks for the permission.
    private var central: CBCentralManager?
    private var wanted: UUID?
    private var peripheral: CBPeripheral?
    private var found: [Found] = []
    private var searching = false
    private var seen = false
    private var heard = Date.distantPast
    private var clock: Timer?

    private func wake() {
        guard central == nil else { return }
        // With the identifier iOS starts the app again when the sensor of a stopped app comes back.
        central = CBCentralManager(delegate: self, queue: .main, options: [CBCentralManagerOptionRestoreIdentifierKey: "sensor"])
    }

    func search(_ on: Bool) {
        searching = on
        if on {
            wake()
            found = []
            onFound(found)
        }
        guard let central, central.state == .poweredOn else { return }
        if on { central.scanForPeripherals(withServices: [service]) } else { central.stopScan() }
    }

    func connect(_ id: UUID) {
        disconnect()
        wanted = id
        wake()
        reach()
        clock = .scheduledTimer(withTimeInterval: 1, repeats: true) { _ in
            MainActor.assumeIsolated { self.checkSilence() }
        }
    }

    func disconnect() {
        clock?.invalidate()
        (wanted, seen, heard) = (nil, false, .distantPast)
        if let peripheral { central?.cancelPeripheralConnection(peripheral) }
        peripheral = nil
    }

    /// Waits for the sensor as long as it takes: on iOS a connection never times out.
    private func reach() {
        guard let wanted, let central else { return }
        switch central.state {
        case .poweredOn: break
        case .unauthorized: return onState(.noPermission)
        case .unknown, .resetting: return onState(seen ? .lost : .looking)
        default: return onState(.bluetoothOff)
        }
        guard let known = central.retrievePeripherals(withIdentifiers: [wanted]).first else { return onState(.looking) }
        onState(seen ? .lost : .looking)
        peripheral = known
        known.delegate = self
        if known.state == .connected { known.discoverServices([service, batteryService]) } else { central.connect(known) }
    }

    /// Sensors send a packet every second. An old number is never shown as current.
    private func checkSilence() {
        guard seen, heard != .distantPast else { return }
        let silence = Date.now.timeIntervalSince(heard)
        if silence > 5 { onState(.lost) }
        if silence > 20, let peripheral {
            heard = .distantPast
            central?.cancelPeripheralConnection(peripheral)
        }
    }
}

extension Strap: CBCentralManagerDelegate, CBPeripheralDelegate {
    // All of these come on the main queue, as asked for in `wake`.

    nonisolated func centralManagerDidUpdateState(_ central: CBCentralManager) {
        MainActor.assumeIsolated {
            if searching, central.state == .poweredOn { search(true) }
            if searching, wanted == nil {
                if central.state == .unauthorized { onState(.noPermission) }
                if central.state == .poweredOff { onState(.bluetoothOff) }
            }
            reach()
        }
    }

    nonisolated func centralManager(_ central: CBCentralManager, willRestoreState state: [String: Any]) {
        MainActor.assumeIsolated {
            let restored = (state[CBCentralManagerRestoredStatePeripheralsKey] as? [CBPeripheral])?.first { $0.identifier == wanted }
            restored?.delegate = self
            if let restored { peripheral = restored }
        }
    }

    nonisolated func centralManager(
        _ central: CBCentralManager, didDiscover peripheral: CBPeripheral, advertisementData: [String: Any], rssi: NSNumber
    ) {
        MainActor.assumeIsolated {
            let id = peripheral.identifier
            let own = advertisementData[CBAdvertisementDataLocalNameKey] as? String ?? peripheral.name
            let next = Found(id: id, name: own ?? String(localized: "Sensor \(String(id.uuidString.suffix(4)))"))
            if let place = found.firstIndex(where: { $0.id == id }) {
                guard own != nil, found[place] != next else { return }
                found[place] = next
            } else {
                found.append(next)
            }
            onFound(found)
        }
    }

    nonisolated func centralManager(_ central: CBCentralManager, didConnect peripheral: CBPeripheral) {
        MainActor.assumeIsolated { peripheral.discoverServices([service, batteryService]) }
    }

    nonisolated func centralManager(_ central: CBCentralManager, didFailToConnect peripheral: CBPeripheral, error: Error?) {
        MainActor.assumeIsolated { reach() }
    }

    nonisolated func centralManager(_ central: CBCentralManager, didDisconnectPeripheral peripheral: CBPeripheral, error: Error?) {
        MainActor.assumeIsolated {
            if peripheral.identifier == wanted { reach() }
        }
    }

    nonisolated func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: Error?) {
        MainActor.assumeIsolated {
            for found in peripheral.services ?? [] {
                peripheral.discoverCharacteristics([rate, battery], for: found)
            }
        }
    }

    nonisolated func peripheral(_ peripheral: CBPeripheral, didDiscoverCharacteristicsFor service: CBService, error: Error?) {
        MainActor.assumeIsolated {
            for what in service.characteristics ?? [] {
                if what.properties.contains(.notify) { peripheral.setNotifyValue(true, for: what) }
                if what.uuid == battery { peripheral.readValue(for: what) }
            }
        }
    }

    nonisolated func peripheral(_ peripheral: CBPeripheral, didUpdateValueFor what: CBCharacteristic, error: Error?) {
        MainActor.assumeIsolated {
            guard let value = what.value, peripheral.identifier == wanted else { return }
            if what.uuid == battery, let percent = value.first, percent <= 100 { onBattery(Int(percent)) }
            if what.uuid == rate, let heart = Heart(packet: value) {
                (seen, heard) = (true, .now)
                onHeart(heart)
            }
        }
    }
}
