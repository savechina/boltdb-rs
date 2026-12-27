import Virtualization
import Foundation
let conf = VZVirtualMachineConfiguration()
let boot = VZLinuxBootLoader(kernelURL: URL(fileURLWithPath:"kernel"))
boot.initialRamdiskURL = URL(fileURLWithPath:"initrd")
boot.commandLine = "console=hvc0 quiet panic=-1 init=/init rdinit=/init"
conf.bootLoader = boot
conf.cpuCount = 3
conf.memorySize = 5 * 1024 * 1024 * 1024
conf.entropyDevices = [VZVirtioEntropyDeviceConfiguration()]
let console = VZVirtioConsoleDeviceSerialPortConfiguration()
console.attachment = VZFileHandleSerialPortAttachment(fileHandleForReading:nil, fileHandleForWriting:FileHandle.standardOutput)
conf.serialPorts = [console]
try conf.validate()
let vm = VZVirtualMachine(configuration:conf)
class Observer: NSObject,VZVirtualMachineDelegate {
    func guestDidStop(_ virtualMachine: VZVirtualMachine) { exit(0) }
    func virtualMachine(_ virtualMachine: VZVirtualMachine, didStopWithError error: Error) { print(error); exit(1) }
}
let observer = Observer()
vm.delegate=observer
vm.start { result in if case let .failure(err) = result {print(err);exit(1)} }
DispatchQueue.main.asyncAfter(deadline:.now()+550) { exit(124) }
dispatchMain()
