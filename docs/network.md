[Guide](README.md)

# Network and cameras

Everything on the network of the house, also without a controller.

![After a scan: 25 devices with kind, services, maker and address](pictures/network.png)

**Scan** finds cameras, Control4 devices, switches, TVs, speakers and computers. Click one to see what it is, which ports answer, and to **open its web page**. It only asks who is there and changes nothing.


![Control4: every controller, and whether it can be reached](pictures/netcontrol4.png)

![Cameras: every camera that was found. One is on the wrong subnet](pictures/cameras.png)

![Wi-Fi: the networks around you, and the best Zigbee channel](pictures/wifi.png)

| Part | What it is for |
|---|---|
| **Devices** | The list. One job for each house, so you can compare later |
| **Control4** | Controllers, whether they can be reached, and the addresses of the project against what is found |
| **Cameras** | Every camera with picture and video address, to see whether the camera or the driver is at fault |
| **Ping**, **Speed**, **Wi-Fi**, **Terminal** | A line that drops, a slow cable, Zigbee against Wi-Fi channels, sign in to a device |
| **Tools** | See below |

![The tools: each says when you need it, with an example](pictures/nettools.png)


![UniFi: sign in with a key from your own console](pictures/unifi.png)

| Tool | When you need it |
|---|---|
| Power outlets | Something hangs on a WattBox and only pulling the plug would help |
| Fixed addresses | Every device the project knows by its address should keep it |
| Address servers | Devices drop out and come back: is there a second router? |
| Switch ports | Something is slow: which port has a link, and how fast? |
| UniFi | See the switches, ports and what hangs on them. Outlets can be seen, not switched yet |
| Ports in use | A controller is not found because another program holds the port |
| Phone sign-in | A door station does not ring |
| MAC and wake | Who made it? Wake it up |
| Subnet, Web request, SNMP, Listen, Share a folder | For when a driver or a device has to be looked into |

| In Composer you did this | Here you do this |
|---|---|
| SDDP Trace | Network > Control4 > **Announcements** |
| Port Checker | Network > Tools > **Ports in use** |
| An IP scanner beside Composer | **Scan** |

## Example

**The TV got a new address.** Network > Control4: it stands there with the old and the new address, and one click updates the project.

---

[← Drivers and the Workshop](drivers.md) &nbsp; · &nbsp; [OvrC →](ovrc.md)
