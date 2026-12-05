//! Minimal DLNA/UPnP discovery.
//!
//! `device_description` renders the XML a DLNA control point fetches after an
//! SSDP `M-SEARCH`. `ssdp_response` builds the UDP reply. `is_m_search` detects
//! discovery probes. The responder itself is started by the server when
//! `ONERARRT_DLNA=1` is set.

use std::net::{Ipv4Addr, SocketAddr};
use uuid::Uuid;

pub const SSDP_ADDR: &str = "239.255.255.250";
pub const SSDP_PORT: u16 = 1900;
pub const DEVICE_TYPE: &str = "urn:schemas-upnp-org:device:MediaServer:1";

const SERVER_ID_KEY: &str = "onerarrt-server";

fn server_id() -> String {
    Uuid::new_v5(&Uuid::NAMESPACE_URL, SERVER_ID_KEY.as_bytes()).to_string()
}

/// True when the datagram is an SSDP discovery probe for a device or all.
pub fn is_m_search(data: &[u8]) -> bool {
    let text = String::from_utf8_lossy(data);
    text.starts_with("M-SEARCH")
        && (text.contains("ssdp:all")
            || text.contains("upnp:rootdevice")
            || text.contains(DEVICE_TYPE)
            || text.contains("urn:schemas-upnp-org:device:MediaServer"))
}

/// Build the SSDP reply for one `M-SEARCH`.
pub fn ssdp_response(base_url: &str, st: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\n\
         CACHE-CONTROL: max-age=1800\r\n\
         EXT:\r\n\
         LOCATION: {base_url}/dlna/description.xml\r\n\
         SERVER: onerarrt/0.1.0 UPnP/1.1 DLNADOC/1.50\r\n\
         ST: {st}\r\n\
         USN: uuid:{id}::{st}\r\n\
         \r\n",
        id = server_id(),
    )
}

/// Render the UPnP device description XML.
pub fn device_description(base_url: &str) -> String {
    let id = server_id();
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<root xmlns="urn:schemas-upnp-org:device-1-0">
  <specVersion><major>1</major><minor>0</minor></specVersion>
  <device>
    <deviceType>{DEVICE_TYPE}</deviceType>
    <friendlyName>onerarrt</friendlyName>
    <manufacturer>onerarrt</manufacturer>
    <modelName>onerarrt</modelName>
    <UDN>uuid:{id}</UDN>
    <serviceList>
      <service>
        <serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType>
        <serviceId>urn:upnp-org:serviceId:ContentDirectory</serviceId>
        <controlURL>/dlna/control</controlURL>
        <eventSubURL>/dlna/event</eventSubURL>
        <SCPDURL>/dlna/scpd.xml</SCPDURL>
      </service>
    </serviceList>
    <presentationURL>{base_url}/</presentationURL>
  </device>
</root>"#
    )
}

/// Run the SSDP responder until the process exits.
///
/// The socket joins the multicast group and replies to discovery probes. A
/// bind failure is logged and the loop stops; discovery is best effort.
pub async fn serve_responder(base_url: String) {
    let addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, SSDP_PORT));
    let socket = match tokio::net::UdpSocket::bind(addr).await {
        Ok(s) => s,
        Err(error) => {
            tracing::warn!(%error, "DLNA SSDP bind failed");
            return;
        }
    };
    let group = Ipv4Addr::new(239, 255, 255, 250);
    if let Err(error) = socket.join_multicast_v4(group, Ipv4Addr::UNSPECIFIED) {
        tracing::warn!(%error, "DLNA multicast join failed");
    }
    let mut buf = [0u8; 2048];
    loop {
        match socket.recv_from(&mut buf).await {
            Ok((len, from)) => {
                if is_m_search(&buf[..len]) {
                    let st = if String::from_utf8_lossy(&buf[..len]).contains("ssdp:all") {
                        "upnp:rootdevice"
                    } else {
                        DEVICE_TYPE
                    };
                    let reply = ssdp_response(&base_url, st);
                    let _ = socket.send_to(reply.as_bytes(), from).await;
                }
            }
            Err(error) => {
                tracing::warn!(%error, "DLNA SSDP receive failed");
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_m_search() {
        let probe = b"M-SEARCH * HTTP/1.1\r\nST: ssdp:all\r\n\r\n";
        assert!(is_m_search(probe));
        assert!(!is_m_search(b"NOTIFY * HTTP/1.1\r\n"));
    }

    #[test]
    fn response_has_location_and_usn() {
        let reply = ssdp_response("http://127.0.0.1:8096", DEVICE_TYPE);
        assert!(reply.starts_with("HTTP/1.1 200 OK"));
        assert!(reply.contains("LOCATION: http://127.0.0.1:8096/dlna/description.xml"));
        assert!(reply.contains("ST: urn:schemas-upnp-org:device:MediaServer:1"));
        assert!(reply.contains("USN: uuid:"));
    }

    #[test]
    fn description_is_valid_xml_shell() {
        let xml = device_description("http://127.0.0.1:8096");
        assert!(xml.contains("<friendlyName>onerarrt</friendlyName>"));
        assert!(xml.contains("<UDN>uuid:"));
        assert!(xml.contains("ContentDirectory:1"));
    }
}

/// Render a DIDL-Lite document for a ContentDirectory `Browse` reply.
pub fn didl_lite(base_url: &str, items: &[(String, String)]) -> String {
    let mut out = String::from(
        r#"<?xml version="1.0" encoding="utf-8"?>
<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/">
"#,
    );
    for (id, title) in items {
        out.push_str(&format!(
            "<item id=\"{}\" parentID=\"0\" restricted=\"1\"><dc:title>{}</dc:title><upnp:class>object.item.videoItem</upnp:class><res protocolInfo=\"http-get:*:video/mp4:*\">{}/Videos/{}/stream</res></item>\n",
            escape(id),
            escape(title),
            base_url.trim_end_matches('/'),
            id,
        ));
    }
    out.push_str("</DIDL-Lite>");
    out
}

/// Wrap a DIDL-Lite body in a SOAP `BrowseResponse` envelope.
pub fn browse_envelope(number_returned: usize, total: usize, didl: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:BrowseResponse xmlns:u="urn:schemas-upnp-org:service:ContentDirectory:1"><Result>{}</Result><NumberReturned>{number_returned}</NumberReturned><TotalMatches>{total}</TotalMatches><UpdateID>1</UpdateID></u:BrowseResponse></s:Body></s:Envelope>"#,
        escape(didl)
    )
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod browse_tests {
    use super::*;

    #[test]
    fn didl_contains_items_and_res_url() {
        let didl = didl_lite(
            "http://127.0.0.1:8096/",
            &[("m1".to_string(), "A & B".to_string())],
        );
        assert!(didl.contains("<dc:title>A &amp; B</dc:title>"));
        assert!(didl.contains("http://127.0.0.1:8096/Videos/m1/stream"));
    }

    #[test]
    fn browse_envelope_escapes_didl() {
        let xml = browse_envelope(1, 1, "<DIDL-Lite></DIDL-Lite>");
        assert!(xml.contains("&lt;DIDL-Lite&gt;"));
        assert!(xml.contains("<NumberReturned>1</NumberReturned>"));
    }
}

/// ContentDirectory service description (SCPD).
pub fn content_directory_scpd() -> String {
    r#"<?xml version="1.0" encoding="utf-8"?>
<scpd xmlns="urn:schemas-upnp-org:service-1-0">
  <specVersion><major>1</major><minor>0</minor></specVersion>
  <actionList>
    <action>
      <name>Browse</name>
      <argumentList>
        <argument><name>ObjectID</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_ObjectID</relatedStateVariable></argument>
        <argument><name>BrowseFlag</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_BrowseFlag</relatedStateVariable></argument>
        <argument><name>Filter</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_Filter</relatedStateVariable></argument>
        <argument><name>StartingIndex</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_Index</relatedStateVariable></argument>
        <argument><name>RequestedCount</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_Count</relatedStateVariable></argument>
        <argument><name>SortCriteria</name><direction>in</direction><relatedStateVariable>A_ARG_TYPE_SortCriteria</relatedStateVariable></argument>
        <argument><name>Result</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Result</relatedStateVariable></argument>
        <argument><name>NumberReturned</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Count</relatedStateVariable></argument>
        <argument><name>TotalMatches</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_Count</relatedStateVariable></argument>
        <argument><name>UpdateID</name><direction>out</direction><relatedStateVariable>A_ARG_TYPE_UpdateID</relatedStateVariable></argument>
      </argumentList>
    </action>
  </actionList>
  <serviceStateTable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_ObjectID</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_Result</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_BrowseFlag</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_Filter</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_SortCriteria</name><dataType>string</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_Index</name><dataType>ui4</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_Count</name><dataType>ui4</dataType></stateVariable>
    <stateVariable sendEvents="no"><name>A_ARG_TYPE_UpdateID</name><dataType>ui4</dataType></stateVariable>
  </serviceStateTable>
</scpd>"#
        .to_string()
}

#[cfg(test)]
mod service_tests {
    use super::*;

    #[test]
    fn scpd_declares_browse() {
        let xml = content_directory_scpd();
        assert!(xml.contains("<action>"));
        assert!(xml.contains("<name>Browse</name>"));
        assert!(xml.contains("A_ARG_TYPE_ObjectID"));
    }
}

/// SOAP envelope for ContentDirectory capability actions.
pub fn capability_envelope(action: &str) -> Option<String> {
    let (response, body) = match action {
        "GetSearchCapabilities" => (
            "GetSearchCapabilitiesResponse",
            "<SearchCaps></SearchCaps>".to_string(),
        ),
        "GetSortCapabilities" => (
            "GetSortCapabilitiesResponse",
            "<SortCaps>dc:title</SortCaps>".to_string(),
        ),
        "GetSystemUpdateID" => ("GetSystemUpdateIDResponse", "<Id>1</Id>".to_string()),
        _ => return None,
    };
    Some(format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:{response} xmlns:u="urn:schemas-upnp-org:service:ContentDirectory:1">{body}</u:{response}></s:Body></s:Envelope>"#
    ))
}

#[cfg(test)]
mod capability_tests {
    use super::*;

    #[test]
    fn capability_envelopes() {
        assert!(
            capability_envelope("GetSortCapabilities")
                .unwrap()
                .contains("dc:title")
        );
        assert!(
            capability_envelope("GetSystemUpdateID")
                .unwrap()
                .contains("<Id>1</Id>")
        );
        assert!(capability_envelope("Unknown").is_none());
    }
}

/// Render DIDL-Lite containers for the root `Browse` reply.
pub fn didl_containers(containers: &[(String, String)]) -> String {
    let mut out = String::from(
        r#"<?xml version="1.0" encoding="utf-8"?>
<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/">
"#,
    );
    for (id, title) in containers {
        out.push_str(&format!(
            "<container id=\"{}\" parentID=\"0\" restricted=\"1\" searchable=\"1\"><dc:title>{}</dc:title><upnp:class>object.container.storageFolder</upnp:class></container>\n",
            escape(id),
            escape(title)
        ));
    }
    out.push_str("</DIDL-Lite>");
    out
}

/// Extract the `<ObjectID>` value from a SOAP Browse request body.
pub fn browse_object_id(body: &str) -> String {
    let lower = body.to_ascii_lowercase();
    if let Some(start) = lower.find("<objectid>") {
        let rest = &body[start + "<objectid>".len()..];
        if let Some(end) = rest.find("</") {
            return rest[..end].trim().to_string();
        }
    }
    "0".to_string()
}

#[cfg(test)]
mod browse_object_tests {
    use super::*;

    #[test]
    fn reads_object_id() {
        let body = "<u:Browse><ObjectID>movies</ObjectID></u:Browse>";
        assert_eq!(browse_object_id(body), "movies");
        assert_eq!(browse_object_id("<u:Browse/>"), "0");
    }

    #[test]
    fn renders_containers() {
        let xml = didl_containers(&[("movies".to_string(), "Movies".to_string())]);
        assert!(xml.contains("object.container.storageFolder"));
        assert!(xml.contains(">Movies<"));
    }
}
