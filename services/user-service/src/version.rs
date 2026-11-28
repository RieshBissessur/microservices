/// Client version gate, preserved from the legacy service: a client is
/// supported when its reported version is not older than the app version.
pub fn version_supported(client_version: f32, app_version: f32) -> bool {
    client_version >= app_version
}

#[cfg(test)]
mod tests;
