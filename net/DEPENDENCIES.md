# What the network tools are built with

Read from `cargo tree` on 2026-12-23; the licence is the one that each crate states itself.
The list is for Linux. What comes on top on Windows and Mac is at the end; it was looked up, not built.
The app has most of this already. **New** means: not in `app/Cargo.lock` before the network tools.

## Can it go into a program that is given to other people?

**Yes, all of it.** No crate forbids it, and none asks us to open our own code. What has to go along:

- **The licence texts** of all crates, as with the rest of the app (MIT, BSD, ISC and Apache-2.0 all ask for that).
- **option-ext 0.2.0 (MPL-2.0)** is the only one with a duty of its own: say in the notices where its source can be found, and publish changes if we ever make some to it. We use it unchanged. It comes with `dirs`, which the app has already.
- **self_cell** (comes with egui) lets us choose between Apache-2.0 and GPL-2.0. We take Apache-2.0.
- **OpenSSL** itself (Apache-2.0) is the library of the system on Linux. A Mac or Windows program has to bring it.
- **The list of makers** (`crates/c4-area-net/data/oui.txt.gz`) is the public list of the IEEE. It claims no copyright in it and does not limit handing it on (as recorded in Debian's package `ieee-data`).

**What must stay out** of a program for other people, for another reason than a licence: the features `testing` of `c4-area-net` and `demo` of `c4-net`. They put a made-up house on the screen, for tests and pictures.

Programs of the system that are asked when they are there, and are never shipped: `nmcli` or `iw` (Wi-Fi), `iperf3` (speed to another computer).

**OpenH264** (Cisco, BSD-2-Clause) plays the live video of cameras. `openh264-sys2` brings its C++ source, and it is compiled with the rest; nothing is downloaded. Its licence text (`upstream/LICENSE` in that crate) goes along with a program that is given to others. That licence is about the program text only: the patents on H.264 are another matter, and what Cisco pays for them covers only the ready-made library from Cisco, not one that is built here. To be looked at before the program is given to other people. It builds on Linux and, for Windows, with mingw's C++ compiler; with NASM on the computer it becomes faster, and works without.

aws-lc-sys, which comes with `russh`, is C code and is compiled with the rest. It builds here with the C compiler that is there. On Windows it may want NASM as well: not tried. `russh` can use `ring` in its place.

## New crates that the tools use themselves

| Crate | Version | Licence | Where | Why |
|---|---|---|---|---|
| hickory-proto | 0.26.4 | MIT OR Apache-2.0 | engine | reads and writes DNS messages: looking up names, and Bonjour |
| md-5 | 0.11.0 | MIT OR Apache-2.0 | engine | digest sign-in of web pages, cameras and telephone servers (their choice, not ours) |
| netdev | 0.48.1 | MIT | engine | the network cards of this computer, their addresses and the router |
| openh264 | 0.9.10 | BSD-2-Clause | engine | the live video of cameras (added Dec 26, 2026) |
| rand | 0.10.5 | MIT OR Apache-2.0 | engine | numbers that nobody can guess, for sign-ins and requests |
| russh | 0.67.1 | Apache-2.0 | engine | SSH in the terminal |
| russh-sftp | 4.0.0 | Apache-2.0 | engine | fetching and sending files over SSH |
| rust_xlsxwriter | 0.107.0 | MIT OR Apache-2.0 | engine | Export to Excel |
| serial2-tokio | 0.1.28 | BSD-2-Clause OR Apache-2.0 | engine | the serial port in the terminal |
| sha1 | 0.11.0 | MIT OR Apache-2.0 | engine | the sign-in that ONVIF cameras ask for |
| vt100 | 0.18.1 | MIT | engine | the screen of the terminal: colours, cursor, full-screen programs |

## Used here, and in the app already

| Crate | Version | Licence | Where | Why |
|---|---|---|---|---|
| base64 | 0.23.1 | MIT OR Apache-2.0 | engine, screens | camera sign-in, web sign-in, pictures in messages |
| chrono | 0.4.46 | MIT OR Apache-2.0 | engine, screens | dates and times |
| dirs | 7.0.0 | MIT OR Apache-2.0 | engine | finds the Documents and the home folder, for exports and for the shared folder |
| eframe | 0.38.1 | MIT OR Apache-2.0 | c4-net | the window of the small program c4-net |
| egui | 0.38.1 | MIT OR Apache-2.0 | screens, c4-net | the screens |
| egui_kittest | 0.38.1 | MIT OR Apache-2.0 | tests | tests that click and type like a person |
| flate2 | 1.1.11 | MIT OR Apache-2.0 | engine | unpacks the list of makers |
| hex | 0.4.3 | MIT OR Apache-2.0 | engine | MAC addresses, digests, bytes in the raw terminal |
| httparse | 1.10.1 | MIT OR Apache-2.0 | engine | reads the answers of web pages of devices |
| image | 0.25.10 | MIT OR Apache-2.0 | screens | unpacks the JPEG and PNG pictures of cameras |
| keyring | 4.2.0 | MIT OR Apache-2.0 | engine | keeps sign-ins in the key store of the computer, never in a file |
| libc | 0.2.192 | MIT OR Apache-2.0 | engine | the parts of ping, route and ARP that only the system can do |
| openssl | 0.10.83 | Apache-2.0 | engine | HTTPS to devices, also to old ones with old certificates |
| roxmltree | 0.21.3 | MIT OR Apache-2.0 | engine | reads the XML of cameras, UPnP and media players |
| serde | 1.0.230 | MIT OR Apache-2.0 | engine, screens | data to and from JSON |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | engine, screens, c4-net | data to and from JSON |
| socket2 | 0.6.7 | MIT OR Apache-2.0 | engine | sockets for ping, multicast and one certain network card |
| tokio | 1.55.0 | MIT | engine, c4-net, tests | runs everything at the same time |
| tokio-openssl | 0.6.5 | MIT OR Apache-2.0 | engine | HTTPS to devices |
| tracing | 0.1.45 | MIT | engine | one line in the log when a job cannot be saved |

## New crates that only come along with those (89)

Nobody calls these directly. Most of them are the ciphers of SSH.

| Comes with | Crate | Version | Licence |
|---|---|---|---|
| openh264 | openh264-sys2 | 0.9.10 | BSD-2-Clause |
| openh264 | nasm-rs | 0.3.2 | MIT OR Apache-2.0 |
| openh264 | wide | 1.8.0 | Zlib OR Apache-2.0 OR MIT |
| hickory-proto | tinyvec | 1.13.3 | Zlib OR Apache-2.0 OR MIT |
| netdev | mac-addr | 0.3.0 | MIT |
| netdev | netlink-packet-core | 0.9.0 | MIT |
| netdev | netlink-packet-route | 0.33.0 | MIT |
| netdev | netlink-sys | 0.9.0 | MIT |
| russh | aead | 0.6.1 | MIT OR Apache-2.0 |
| russh | aes-gcm | 0.11.1 | Apache-2.0 OR MIT |
| russh | argon2 | 0.6.0 | MIT OR Apache-2.0 |
| russh | base16ct | 1.0.0 | Apache-2.0 OR MIT |
| russh | base64ct | 1.8.3 | Apache-2.0 OR MIT |
| russh | bcrypt-pbkdf | 0.11.0 | MIT OR Apache-2.0 |
| russh | blake2 | 0.11.0 | MIT OR Apache-2.0 |
| russh | blowfish | 0.10.0 | MIT OR Apache-2.0 |
| russh | crypto-bigint | 0.7.12 | Apache-2.0 OR MIT |
| russh | crypto-primes | 0.7.2 | Apache-2.0 OR MIT |
| russh | ctr | 0.10.1 | MIT OR Apache-2.0 |
| russh | curve25519-dalek | 5.1.0 | BSD-3-Clause |
| russh | curve25519-dalek-derive | 0.1.1 | MIT OR Apache-2.0 |
| russh | delegate | 0.13.5 | MIT OR Apache-2.0 |
| russh | der | 0.8.3 | Apache-2.0 OR MIT |
| russh | ecdsa | 0.17.1 | Apache-2.0 OR MIT |
| russh | ed25519 | 3.0.0 | Apache-2.0 OR MIT |
| russh | ed25519-dalek | 3.0.0 | BSD-3-Clause |
| russh | elliptic-curve | 0.14.3 | Apache-2.0 OR MIT |
| russh | enum_dispatch | 0.3.13 | MIT OR Apache-2.0 |
| russh | ff | 0.14.0 | MIT OR Apache-2.0 |
| russh | futures | 0.3.34 | MIT OR Apache-2.0 |
| russh | futures-executor | 0.3.34 | MIT OR Apache-2.0 |
| russh | ghash | 0.6.0 | Apache-2.0 OR MIT |
| russh | group | 0.14.0 | MIT OR Apache-2.0 |
| russh | hex-literal | 1.1.0 | MIT OR Apache-2.0 |
| russh | keccak | 0.2.4 | Apache-2.0 OR MIT |
| russh | kem | 0.3.0 | Apache-2.0 OR MIT |
| russh | md5 | 0.8.1 | Apache-2.0 OR MIT |
| russh | ml-dsa | 0.1.3 | Apache-2.0 OR MIT |
| russh | ml-kem | 0.3.8 | Apache-2.0 OR MIT |
| russh | module-lattice | 0.2.7 | Apache-2.0 OR MIT |
| russh | nix | 0.31.4 | MIT |
| russh | num-bigint | 0.5.1 | MIT OR Apache-2.0 |
| russh | p256 | 0.14.0 | Apache-2.0 OR MIT |
| russh | p384 | 0.14.0 | Apache-2.0 OR MIT |
| russh | p521 | 0.14.1 | Apache-2.0 OR MIT |
| russh | pbkdf2 | 0.13.0 | MIT OR Apache-2.0 |
| russh | pem-rfc7468 | 1.0.0 | Apache-2.0 OR MIT |
| russh | pkcs1 | 0.8.0 | Apache-2.0 OR MIT |
| russh | pkcs5 | 0.8.1 | Apache-2.0 OR MIT |
| russh | pkcs8 | 0.11.0 | Apache-2.0 OR MIT |
| russh | poly1305 | 0.9.1 | Apache-2.0 OR MIT |
| russh | polyval | 0.7.3 | Apache-2.0 OR MIT |
| russh | primefield | 0.14.0 | Apache-2.0 OR MIT |
| russh | primeorder | 0.14.0 | Apache-2.0 OR MIT |
| russh | rfc6979 | 0.6.0 | Apache-2.0 OR MIT |
| russh | rsa | 0.10.0 | MIT OR Apache-2.0 |
| russh | russh-cryptovec | 0.66.2 | Apache-2.0 |
| russh | russh-util | 0.66.0 | Apache-2.0 |
| russh | salsa20 | 0.11.0 | MIT OR Apache-2.0 |
| russh | scrypt | 0.12.0 | MIT OR Apache-2.0 |
| russh | sec1 | 0.8.1 | Apache-2.0 OR MIT |
| russh | sha3 | 0.12.0 | MIT OR Apache-2.0 |
| russh | shake | 0.1.0 | MIT OR Apache-2.0 |
| russh | signature | 3.0.0 | Apache-2.0 OR MIT |
| russh | spki | 0.8.1 | Apache-2.0 OR MIT |
| russh | sponge-cursor | 0.1.0 | MIT OR Apache-2.0 |
| russh | ssh-cipher | 0.4.0 | Apache-2.0 OR MIT |
| russh | ssh-derive | 0.4.2 | Apache-2.0 OR MIT |
| russh | ssh-encoding | 0.4.2 | Apache-2.0 OR MIT |
| russh | ssh-key | 0.7.1 | Apache-2.0 OR MIT |
| russh | universal-hash | 0.6.1 | MIT OR Apache-2.0 |
| russh | wnaf | 0.14.1 | Apache-2.0 OR MIT |
| russh-sftp | dashmap | 6.2.1 | MIT |
| russh-sftp | hashbrown | 0.14.5 | MIT OR Apache-2.0 |
| russh-sftp | jiff | 1.1.1 | Unlicense OR MIT |
| russh-sftp | jiff-core | 1.1.1 | Unlicense OR MIT |
| russh-sftp | serde_bytes | 0.11.19 | MIT OR Apache-2.0 |
| russh-sftp | tokio-util | 0.7.20 | MIT |
| serial2-tokio | serial2 | 0.2.41 | BSD-2-Clause OR Apache-2.0 |
| vt100 | vte | 0.15.0 | Apache-2.0 OR MIT |
| hickory-proto, rand, russh | chacha20 | 0.10.2 | MIT OR Apache-2.0 |
| hickory-proto, keyring, russh-sftp | critical-section | 1.2.0 | MIT OR Apache-2.0 |
| hickory-proto, russh | data-encoding | 2.11.1 | MIT |
| keyring, russh, russh-sftp | futures-channel | 0.3.34 | MIT OR Apache-2.0 |
| keyring, russh, russh-sftp | futures-sink | 0.3.34 | MIT OR Apache-2.0 |
| hickory-proto, netdev | ipnet | 2.12.3 | MIT OR Apache-2.0 |
| hickory-proto, keyring, md-5, rand, russh, rust_xlsxwriter, sha1 | rand_core | 0.10.1 | MIT OR Apache-2.0 |
| hickory-proto, russh, russh-sftp | thiserror | 2.0.22 | MIT OR Apache-2.0 |
| hickory-proto, russh, russh-sftp | thiserror-impl | 2.0.22 | MIT OR Apache-2.0 |

## Only on Windows or Mac (35)

`windows-sys` 0.61 is used by the tools themselves, for ping. The rest comes along with the others.

| Where | Crate | Version | Licence | In the app already |
|---|---|---|---|---|
| Mac | apple-native-keyring-store | 1.0.3 | MIT OR Apache-2.0 | yes |
| Mac | block2 | 0.6.2 | MIT | yes |
| Mac | core-foundation | 0.10.1 | MIT OR Apache-2.0 | yes |
| Mac | core-foundation-sys | 0.8.7 | MIT OR Apache-2.0 | yes |
| Mac | deranged | 0.5.9 | MIT OR Apache-2.0 | no |
| Mac | dispatch2 | 0.3.1 | Zlib OR Apache-2.0 OR MIT | yes |
| Mac | nix | 0.32.0 | MIT | yes |
| Mac | num-conv | 0.2.2 | MIT OR Apache-2.0 | no |
| Mac | objc2 | 0.6.5 | MIT | yes |
| Mac | objc2-core-foundation | 0.3.2 | Zlib OR Apache-2.0 OR MIT | yes |
| Mac | objc2-encode | 4.1.0 | MIT | yes |
| Mac | objc2-system-configuration | 0.3.2 | Zlib OR Apache-2.0 OR MIT | no |
| Windows | pageant | 0.2.5 | Apache-2.0 | no |
| Mac | plist | 1.11.0 | MIT | no |
| Mac | powerfmt | 0.2.1 | MIT OR Apache-2.0 | no |
| Mac | quick-xml | 0.42.0 | MIT | no |
| Mac | security-framework | 3.7.0 | MIT OR Apache-2.0 | yes |
| Mac | security-framework-sys | 2.17.0 | MIT OR Apache-2.0 | yes |
| Mac | time | 0.3.55 | MIT OR Apache-2.0 | no |
| Mac | time-core | 0.1.9 | MIT OR Apache-2.0 | no |
| Windows | windows | 0.62.2 | MIT OR Apache-2.0 | yes |
| Windows | windows-collections | 0.3.2 | MIT OR Apache-2.0 | yes |
| Windows | windows-core | 0.62.2 | MIT OR Apache-2.0 | yes |
| Windows | windows-future | 0.3.2 | MIT OR Apache-2.0 | yes |
| Windows | windows-implement | 0.60.2 | MIT OR Apache-2.0 | yes |
| Windows | windows-interface | 0.59.3 | MIT OR Apache-2.0 | yes |
| Windows | windows-link | 0.101.0 | MIT OR Apache-2.0 | yes |
| Windows | windows-link | 0.2.1 | MIT OR Apache-2.0 | yes |
| Windows | windows-native-keyring-store | 1.1.0 | MIT OR Apache-2.0 | yes |
| Windows | windows-numerics | 0.3.1 | MIT OR Apache-2.0 | yes |
| Windows | windows-result | 0.4.1 | MIT OR Apache-2.0 | yes |
| Windows | windows-strings | 0.5.1 | MIT OR Apache-2.0 | yes |
| Windows | windows-sys | 0.101.0 | MIT OR Apache-2.0 | yes |
| Windows | windows-sys | 0.61.2 | MIT OR Apache-2.0 | yes |
| Windows | windows-threading | 0.2.1 | MIT OR Apache-2.0 | yes |
