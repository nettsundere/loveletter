// Starts the lume-made macOS VM for `cargo xtask ui-macos` with no sound
// device. lume always gives a VM the host's microphone as audio input, and
// macOS then asks the person at the Mac whether the terminal may use the
// microphone. The UI suite needs no sound, so this runner leaves it out; the
// rest matches lume's own configuration (same disk, firmware, machine
// identity and network address, so the VM keeps its IP and its setup).
//
// Usage: run-vm <vm directory> <directory to share read-only as "loveletter">
//        run-vm --check <restore image>   (exit 0 when this Mac can install it)
// Runs until the guest shuts down; SIGTERM or SIGINT stops it at once.
// Built by xtask with swiftc and signed with the virtualization entitlement.

import Foundation
import Virtualization

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(("run-vm: " + message + "\n").data(using: .utf8)!)
    exit(1)
}

let arguments = CommandLine.arguments

if arguments.count == 3 && arguments[1] == "--check" {
    VZMacOSRestoreImage.load(from: URL(fileURLWithPath: arguments[2])) { result in
        switch result {
        case .failure(let error):
            fail("cannot read the restore image: \(error.localizedDescription)")
        case .success(let image):
            // A Mac installs a guest only up to its own macOS version.
            let host = ProcessInfo.processInfo.operatingSystemVersion
            let guest = image.operatingSystemVersion
            guard guest.majorVersion <= host.majorVersion else {
                fail("macOS \(guest.majorVersion) needs this Mac on macOS \(guest.majorVersion) or later; it runs \(host.majorVersion).\(host.minorVersion).\(host.patchVersion)")
            }
            guard image.isSupported, image.mostFeaturefulSupportedConfiguration?.hardwareModel.isSupported == true else {
                fail("macOS \(image.operatingSystemVersion.majorVersion).\(image.operatingSystemVersion.minorVersion) needs a newer host than this Mac")
            }
            print("run-vm: this Mac can install macOS \(image.operatingSystemVersion.majorVersion).\(image.operatingSystemVersion.minorVersion) (build \(image.buildVersion))")
            exit(0)
        }
    }
    RunLoop.main.run()
}
guard arguments.count == 3 else { fail("usage: run-vm <vm directory> <shared directory>") }
let vmDir = URL(fileURLWithPath: arguments[1])
let shared = URL(fileURLWithPath: arguments[2])

guard let configData = try? Data(contentsOf: vmDir.appendingPathComponent("config.json")),
      let config = try? JSONSerialization.jsonObject(with: configData) as? [String: Any]
else { fail("no readable config.json in \(vmDir.path)") }

func decoded(_ key: String) -> Data {
    guard let text = config[key] as? String, let data = Data(base64Encoded: text) else {
        fail("config.json has no \(key)")
    }
    return data
}

let platform = VZMacPlatformConfiguration()
guard let model = VZMacHardwareModel(dataRepresentation: decoded("hardwareModel")), model.isSupported else {
    fail("this Mac cannot run the VM's hardware model")
}
platform.hardwareModel = model
guard let identity = VZMacMachineIdentifier(dataRepresentation: decoded("machineIdentifier")) else {
    fail("config.json has an unreadable machineIdentifier")
}
platform.machineIdentifier = identity
platform.auxiliaryStorage = VZMacAuxiliaryStorage(contentsOf: vmDir.appendingPathComponent("nvram.bin"))

let vm = VZVirtualMachineConfiguration()
vm.platform = platform
vm.bootLoader = VZMacOSBootLoader()
vm.cpuCount = (config["cpuCount"] as? Int) ?? 4
vm.memorySize = (config["memorySize"] as? NSNumber)?.uint64Value ?? (8 << 30)

// One large low-density display: the app's windows and every sheet fit on it
// whole, as they do on a desktop Mac.
let graphics = VZMacGraphicsDeviceConfiguration()
graphics.displays = [VZMacGraphicsDisplayConfiguration(widthInPixels: 1920, heightInPixels: 1200, pixelsPerInch: 80)]
vm.graphicsDevices = [graphics]

do {
    let disk = try VZDiskImageStorageDeviceAttachment(url: vmDir.appendingPathComponent("disk.img"), readOnly: false)
    vm.storageDevices = [VZVirtioBlockDeviceConfiguration(attachment: disk)]
} catch {
    fail("cannot open the VM's disk: \(error.localizedDescription)")
}

let network = VZVirtioNetworkDeviceConfiguration()
network.attachment = VZNATNetworkDeviceAttachment()
if let mac = config["macAddress"] as? String, let address = VZMACAddress(string: mac) {
    network.macAddress = address
}
vm.networkDevices = [network]

vm.keyboards = [VZMacKeyboardConfiguration()]
vm.pointingDevices = [VZMacTrackpadConfiguration()]
vm.entropyDevices = [VZVirtioEntropyDeviceConfiguration()]
vm.memoryBalloonDevices = [VZVirtioTraditionalMemoryBalloonDeviceConfiguration()]

let share = VZVirtioFileSystemDeviceConfiguration(tag: VZVirtioFileSystemDeviceConfiguration.macOSGuestAutomountTag)
share.share = VZMultipleDirectoryShare(directories: ["loveletter": VZSharedDirectory(url: shared, readOnly: true)])
vm.directorySharingDevices = [share]
// No audioDevices: no microphone, so no prompt on the host.

do {
    try vm.validate()
} catch {
    fail("the VM's configuration is not valid: \(error.localizedDescription)")
}

final class Watcher: NSObject, VZVirtualMachineDelegate {
    func guestDidStop(_ virtualMachine: VZVirtualMachine) { exit(0) }
    func virtualMachine(_ virtualMachine: VZVirtualMachine, didStopWithError error: Error) {
        fail("the VM stopped: \(error.localizedDescription)")
    }
}

let machine = VZVirtualMachine(configuration: vm)
let watcher = Watcher()
machine.delegate = watcher

var signalSources: [DispatchSourceSignal] = []
for sig in [SIGTERM, SIGINT] {
    signal(sig, SIG_IGN)
    let source = DispatchSource.makeSignalSource(signal: sig, queue: .main)
    source.setEventHandler {
        machine.stop { _ in exit(0) }
    }
    source.resume()
    signalSources.append(source)
}

machine.start { result in
    if case .failure(let error) = result {
        fail("the VM did not start: \(error.localizedDescription)")
    }
    print("run-vm: started")
}
RunLoop.main.run()
