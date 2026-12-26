# UniFi: how a console answers

Read on 2026-12-25 from one real console with its owner's key, only GET requests. Values are left out: `<String>` and so on is the kind of value. What is not here was not seen.

- Cloud way (works from anywhere): `https://api.ui.com`, header `X-API-KEY: <key of the owner's UI account>`. Lists carry `data` and maybe `nextToken` (send it back as `?nextToken=`).
  - `GET /v1/hosts` the consoles: `id`, `reportedState.name`.
  - `/v1/connector/consoles/{hostId}/proxy/{path}` hands `path` to that console with the same method and body.
- Paths on the console (`network/...`):
  - `network/integration/v1/sites`, `.../sites/{id}/devices`, `.../devices/{id}`, `.../sites/{id}/clients`: official Network API. Lists have `offset`, `limit`, `count`, `totalCount`, `data`: page through them.
  - `network/api/s/default/stat/device` (`port_table`, `outlet_table`), `stat/sta` (who is connected: `sw_mac` + `sw_port`), `rest/user` (`use_fixedip`, `fixed_ip`): the older API, answers `{ data: [...] }`. The owner's notes say `PUT rest/user/{_id}` and `PUT rest/device/{_id}` work through the cloud way; there is no GET for `rest/device`.
- Not seen: a console with outlets, the way without the cloud, any answer to a change.


## sites

{"offset":"<Int32>","limit":"<Int32>","count":"<Int32>","totalCount":"<Int32>","data":[{"id":"<String>","internalReference":"<String>","name":"<String>"}]}

## devices

{"offset":"<Int32>","limit":"<Int32>","count":"<Int32>","totalCount":"<Int32>","data":[{"id":"<String>","macAddress":"<String>","ipAddress":"<String>","name":"<String>","model":"<String>","state":"ONLINE","supported":"<Boolean>","firmwareVersion":"<String>","firmwareUpdatable":"<Boolean>","features":["switching"],"interfaces":["ports"]},{"id":"<String>","macAddress":"<String>","ipAddress":"<String>","name":"<String>","model":"<String>","state":"ONLINE","supported":"<Boolean>","firmwareVersion":"<String>","firmwareUpdatable":"<Boolean>","features":["accessPoint"],"interfaces":["radios"]}]}

## device

{"id":"<String>","macAddress":"<String>","ipAddress":"<String>","name":"<String>","model":"<String>","supported":"<Boolean>","state":"ONLINE","firmwareVersion":"<String>","firmwareUpdatable":"<Boolean>","adoptedAt":"<String>","provisionedAt":"<String>","configurationId":"<String>","uplink":{"deviceId":"<String>"},"features":{"switching":{"lags":[]}},"interfaces":{"ports":[{"idx":"<Int32>","state":"UP","connector":"RJ45","maxSpeedMbps":2500,"speedMbps":100,"poe":{"standard":"802.3at","type":2,"enabled":true,"state":"UP"}},{"idx":"<Int32>","state":"UP","connector":"RJ45","maxSpeedMbps":2500,"speedMbps":100,"poe":{"standard":"802.3at","type":2,"enabled":true,"state":"UP"}}]}}

## clients

{"offset":"<Int32>","limit":"<Int32>","count":"<Int32>","totalCount":"<Int32>","data":[{"type":"WIRED","id":"<String>","name":"<String>","connectedAt":"<String>","ipAddress":"<String>","macAddress":"<String>","uplinkDeviceId":"<String>","access":{"type":"DEFAULT"}},{"type":"WIRED","id":"<String>","name":"<String>","connectedAt":"<String>","ipAddress":"<String>","macAddress":"<String>","uplinkDeviceId":"<String>","access":{"type":"DEFAULT"}}]}

## stat-device-types

[{"type":"uap","ports":"<Int32>","outlets":"<Int32>"},{"type":"uap","ports":"<Int32>","outlets":"<Int32>"}]

## stat-device-ports

{"type":"usw","port_table":[{"port_idx":1,"media":"2P5GE","port_poe":"<Boolean>","poe_caps":3,"speed_caps":"<Int32>","last_connection":{"connected":"<Boolean>","last_seen":"<Int32>","mac":"<String>","connected_at":"<Int32>","ip":"<String>"},"op_mode":"switch","forward":"<String>","poe_mode":"auto","anomalies":"<Int32>","autoneg":"<Boolean>","dot1x_mode":"<String>","dot1x_status":"<String>","enable":"<Boolean>","flowctrl_rx":"<Boolean>","flowctrl_tx":"<Boolean>","full_duplex":"<Boolean>","is_uplink":"<Boolean>","jumbo":"<Boolean>","link_down_count":"<Int32>","mac_table_count":"<Int32>","poe_class":"<String>","poe_current":"<String>","poe_enable":"<Boolean>","poe_good":"<Boolean>","poe_power":"<String>","poe_voltage":"<String>","port_caps":"<Int32>","rx_broadcast":"<Int32>","rx_bytes":"<Int64>","rx_dropped":"<Int32>","rx_errors":"<Int32>","rx_multicast":"<Int32>","rx_packets":"<Int32>","satisfaction":"<Int32>","satisfaction_reason":"<Int32>","speed":100,"stp_edge_port":"<Boolean>","stp_pathcost":"<Int32>","stp_role":"<String>","stp_state":"<String>","stp_state_change_count":[{"change_count":"<Int32>","mst":"<Int32>"}],"tx_broadcast":"<Int32>","tx_bytes":"<Int64>","tx_dropped":"<Int32>","tx_errors":"<Int32>","tx_multicast":"<Int32>","tx_packets":"<Int32>","up":"<Boolean>","custom_anomalies":"<Int32>","tx_bytes-r":"<Decimal>","rx_bytes-r":"<Decimal>","bytes-r":"<Decimal>","name":"<String>","enabled":true,"masked":"<Boolean>","aggregated_by":"<Boolean>"},{"port_idx":2,"media":"2P5GE","port_poe":"<Boolean>","poe_caps":3,"speed_caps":"<Int32>","last_connection":{"connected":"<Boolean>","last_seen":"<Int32>","mac":"<String>","connected_at":"<Int32>","ip":"<String>"},"op_mode":"switch","forward":"<String>","poe_mode":"auto","anomalies":"<Int32>","autoneg":"<Boolean>","dot1x_mode":"<String>","dot1x_status":"<String>","enable":"<Boolean>","flowctrl_rx":"<Boolean>","flowctrl_tx":"<Boolean>","full_duplex":"<Boolean>","is_uplink":"<Boolean>","jumbo":"<Boolean>","link_down_count":"<Int32>","mac_table_count":"<Int32>","poe_class":"<String>","poe_current":"<String>","poe_enable":"<Boolean>","poe_good":"<Boolean>","poe_power":"<String>","poe_voltage":"<String>","port_caps":"<Int32>","rx_broadcast":"<Int32>","rx_bytes":"<Int64>","rx_dropped":"<Int32>","rx_errors":"<Int32>","rx_multicast":"<Int32>","rx_packets":"<Int32>","satisfaction":"<Int32>","satisfaction_reason":"<Int32>","speed":100,"stp_edge_port":"<Boolean>","stp_pathcost":"<Int32>","stp_role":"<String>","stp_state":"<String>","stp_state_change_count":[{"change_count":"<Int32>","mst":"<Int32>"}],"tx_broadcast":"<Int32>","tx_bytes":"<Int64>","tx_dropped":"<Int32>","tx_errors":"<Int32>","tx_multicast":"<Int32>","tx_packets":"<Int32>","up":"<Boolean>","custom_anomalies":"<Int32>","tx_bytes-r":"<Decimal>","rx_bytes-r":"<Decimal>","bytes-r":"<Decimal>","name":"<String>","enabled":true,"masked":"<Boolean>","aggregated_by":"<Boolean>"}],"port_overrides":null}

## stat-device-outlets

{"type":null,"outlet_table":null,"outlet_overrides":null}

## stat-sta

{"site_id":"<String>","assoc_time":"<Int32>","latest_assoc_time":"<Int32>","oui":"<String>","user_id":"<String>","_id":"<String>","mac":"<String>","blocked":"<Boolean>","use_fixedip":false,"is_guest":"<Boolean>","is_wired":true,"noted":"<Boolean>","local_dns_record_enabled":"<Boolean>","fixed_ap_enabled":"<Boolean>","usergroup_id":"<String>","last_seen":"<Int32>","first_seen":"<Int32>","virtual_network_override_enabled":"<Boolean>","last_ip":"<String>","last_uplink_name":"<String>","disconnect_timestamp":"<Int32>","fingerprint_engine_version":"<String>","confidence":"<Int32>","last_uplink_mac":"<String>","last_uplink_remote_port":"<Int32>","last_connection_network_name":"<String>","fingerprint_source":"<Int32>","dev_family":"<Int32>","dev_id":"<Int32>","last_connection_network_id":"<String>","dev_cat":"<Int32>","os_name":"<Int32>","dev_vendor":"<Int32>","_uptime_by_ugw":"<Int32>","_last_seen_by_ugw":"<Int32>","_is_guest_by_ugw":"<Boolean>","ip":"<String>","gw_mac":"<String>","gw_vlan":"<Int32>","network":"<String>","network_id":"<String>","_last_reachable_by_gw":"<Int32>","satisfaction_avg":{"total":"<Int32>","count":"<Int32>"},"uptime":"<Int32>","eagerly_discovered":"<Boolean>","wired-tx_bytes":"<Int32>","wired-rx_bytes":"<Int32>","wired-tx_packets":"<Int32>","wired-rx_packets":"<Int32>","qos_policy_applied":"<Boolean>","_uptime_by_usw":"<Int32>","_last_seen_by_usw":"<Int32>","_is_guest_by_usw":"<Boolean>","sw_mac":"<String>","sw_port":"<Int32>","wired_rate_mbps":"<Int32>","sw_depth":"<Int32>","anomalies":"<Int32>","wired-tx_bytes-r":"<Decimal>","wired-rx_bytes-r":"<Decimal>","tx_retries":"<Int32>","wifi_tx_attempts":"<Int32>","wifi_tx_dropped":"<Int32>","wifi_tx_retries_percentage":"<Decimal>","vlan":"<Int32>","satisfaction":"<Int32>"}

## rest-user-fixed

{"_id":"<String>","mac":"<String>","blocked":"<Boolean>","use_fixedip":true,"is_guest":"<Boolean>","is_wired":true,"noted":"<Boolean>","local_dns_record_enabled":"<Boolean>","fixed_ap_enabled":"<Boolean>","hostname":"<String>","usergroup_id":"<String>","fixed_ip":"<String>","last_seen":"<Int32>","first_seen":"<Int32>","virtual_network_override_enabled":"<Boolean>","site_id":"<String>","last_ip":"<String>","last_uplink_name":"<String>","oui":"<String>","disconnect_timestamp":"<Int32>","fingerprint_engine_version":"<String>","confidence":"<Int32>","last_uplink_mac":"<String>","last_connection_network_name":"<String>","fingerprint_source":"<Int32>","dev_family":"<Int32>","dev_id":"<Int32>","last_connection_network_id":"<String>","network_id":"<String>","dev_cat":"<Int32>","os_name":"<Int32>","dev_vendor":"<Int32>"}
