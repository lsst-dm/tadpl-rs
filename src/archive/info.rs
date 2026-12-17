//! What an archive says about itself.

use super::ArchiveFormat;
use super::url::{unquote, urlparse};
use crate::error::{Error, Result, py_repr};

/// What an archive says about itself, as Python's `ArchiveInfo` does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveInfo {
    format: ArchiveFormat,
    schema_url: String,
    schema_name: String,
    schema_version: String,
    format_version: Option<i64>,
}

impl ArchiveInfo {
    /// Describe an archive whose top-level tree has the schema at `schema_url`.
    ///
    /// The URL must have the `https://{host}/.../schemas/{name}-{version}` form, as Python's
    /// `ArchiveInfo.from_schema_url` requires, so that text written by another tool cannot
    /// choose the schema.
    /// The URL is parsed as Python's `lsst.resources.ResourcePath` parses it: `http` and
    /// `https` in any case, any host, the raw path for the directory check and the
    /// unquoted last path segment for the name and version, split at its last `-`.
    /// `format_version` is the container layout version, such as FITS `FMTVER`, or `None`
    /// for a format without one.
    ///
    /// Fails with [`Error::Invalid`] and Python's message.
    /// Python's `ResourcePath` refuses a scheme it does not know with its own message before
    /// the form check; this reports the form check's message for every scheme other than
    /// `http` and `https`.
    pub fn from_schema_url(
        format: ArchiveFormat,
        schema_url: &str,
        format_version: Option<i64>,
    ) -> Result<ArchiveInfo> {
        let form_error = || {
            Error::Invalid(format!(
                "Schema URL {} does not have the required \
                 https://{{host}}/.../schemas/{{name}}-{{version}} form; \
                 this file was not written by tadpl.",
                py_repr(schema_url)
            ))
        };
        // `ResourcePath` percent-encodes text that has no `://`, does not start with `file:`
        // and holds no upper-case `%XX` escape, which encodes any `:` and so leaves no scheme.
        if !schema_url.contains("://")
            && !schema_url.starts_with("file:")
            && !has_upper_case_escape(schema_url)
        {
            return Err(form_error());
        }
        let parts = urlparse(schema_url).map_err(Error::Invalid)?;
        let segments: Vec<&str> = parts.path.trim_end_matches('/').split('/').collect();
        if !matches!(parts.scheme.as_str(), "http" | "https")
            || parts.netloc.is_empty()
            || segments.len() < 2
            || segments[segments.len() - 2] != "schemas"
        {
            return Err(form_error());
        }
        let tail = parts.path.rsplit_once('/').map_or("", |(_, last)| last);
        let tail = unquote(tail);
        let (name, version) = tail.rsplit_once('-').unwrap_or(("", ""));
        if name.is_empty() || version.is_empty() {
            return Err(Error::Invalid(format!(
                "Cannot parse schema name/version from URL {}.",
                py_repr(schema_url)
            )));
        }
        Ok(ArchiveInfo {
            format,
            schema_url: schema_url.to_owned(),
            schema_name: name.to_owned(),
            schema_version: version.to_owned(),
            format_version,
        })
    }

    /// Container format.
    pub fn format(&self) -> ArchiveFormat {
        self.format
    }

    /// Schema URL of the top-level tree, as the file records it.
    pub fn schema_url(&self) -> &str {
        &self.schema_url
    }

    /// Schema name parsed from the schema URL, such as `visit_image`.
    pub fn schema_name(&self) -> &str {
        &self.schema_name
    }

    /// Schema version parsed from the schema URL, such as `1.1.0`.
    pub fn schema_version(&self) -> &str {
        &self.schema_version
    }

    /// Container layout version, such as FITS `FMTVER`; `None` for JSON, which has none.
    pub fn format_version(&self) -> Option<i64> {
        self.format_version
    }
}

/// Whether `text` holds a `%` followed by two upper-case hexadecimal digits,
/// the escapes `lsst.resources` looks for before quoting a path.
fn has_upper_case_escape(text: &str) -> bool {
    let upper_hex = |b: &u8| b.is_ascii_digit() || (b'A'..=b'F').contains(b);
    text.as_bytes()
        .windows(3)
        .any(|w| w[0] == b'%' && upper_hex(&w[1]) && upper_hex(&w[2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form_error(url: &str) -> String {
        format!(
            "Schema URL {} does not have the required \
             https://{{host}}/.../schemas/{{name}}-{{version}} form; \
             this file was not written by tadpl.",
            py_repr(url)
        )
    }

    fn name_error(url: &str) -> String {
        format!(
            "Cannot parse schema name/version from URL {}.",
            py_repr(url)
        )
    }

    /// Results of Python's `ArchiveInfo.from_schema_url` for each URL.
    #[test]
    fn from_schema_url_matches_python() {
        for (url, name, version) in [
            (
                "https://images.lsst.io/schemas/visit_image-1.1.0",
                "visit_image",
                "1.1.0",
            ),
            (
                "http://images.lsst.io/schemas/visit_image-1.1.0",
                "visit_image",
                "1.1.0",
            ),
            (
                "HTTPS://images.lsst.io/schemas/visit_image-1.1.0",
                "visit_image",
                "1.1.0",
            ),
            (
                "https://images.lsst.io/a/b/schemas/visit_image-1.1.0",
                "visit_image",
                "1.1.0",
            ),
            (
                "https://images.lsst.io//schemas/visit_image-1.1.0",
                "visit_image",
                "1.1.0",
            ),
            (
                "https://images.lsst.io/schemas/visit_image-1.1.0?x=1/schemas/y",
                "visit_image",
                "1.1.0",
            ),
            (
                "https://images.lsst.io/schemas/visit_image-1.1.0#frag",
                "visit_image",
                "1.1.0",
            ),
            (
                "https://images.lsst.io/schemas/visit_image-1.1.0;p",
                "visit_image",
                "1.1.0",
            ),
            (
                "https://images.lsst.io/schemas/visit%5Fimage-1.1.0",
                "visit_image",
                "1.1.0",
            ),
            (
                "https://images.lsst.io/schemas/visit%2dimage-1.1.0",
                "visit-image",
                "1.1.0",
            ),
            (
                "https://images.lsst.io/schemas/visit%ff%e2%82image-1.1.0",
                "visit\u{fffd}\u{fffd}image",
                "1.1.0",
            ),
            (
                "https://images.lsst.io/schemas/vis\u{e9}%41-1.1.0",
                "vis\u{e9}A",
                "1.1.0",
            ),
            (
                "https://images.lsst.io/schemas/visit_image-1.1%",
                "visit_image",
                "1.1%",
            ),
            (
                "https://images.lsst.io/x/../schemas/visit_image-1.1.0",
                "visit_image",
                "1.1.0",
            ),
            (
                "https://user@images.lsst.io:8080/schemas/visit_image-1.1.0",
                "visit_image",
                "1.1.0",
            ),
            ("https://images.lsst.io/schemas/a-b-1.0", "a-b", "1.0"),
            (
                " https://images.lsst.io/schemas/visit_image-1.1.0",
                "visit_image",
                "1.1.0",
            ),
            (
                "\u{0}\u{1f}https://images.lsst.io/schemas/visit_image-1.1.0",
                "visit_image",
                "1.1.0",
            ),
            (
                "https://images.lsst.io/schemas/visit_image-1.1.0 ",
                "visit_image",
                "1.1.0 ",
            ),
            (
                "https:/\t/images.lsst.io/schemas/visit%5Fimage-1.1.0",
                "visit_image",
                "1.1.0",
            ),
            ("https://[::1]/schemas/x-1.0", "x", "1.0"),
            ("https://[::1]:8080/schemas/x-1.0", "x", "1.0"),
            ("https://[fe80::1%25eth0]/schemas/x-1.0", "x", "1.0"),
            ("https://[::ffff:1.2.3.4]/schemas/x-1.0", "x", "1.0"),
            ("https://[v1.x]/schemas/x-1.0", "x", "1.0"),
            ("https://u@[::1]/schemas/x-1.0", "x", "1.0"),
            ("https://im\u{e4}ges.lsst.io/schemas/x-1.0", "x", "1.0"),
            (
                "https://images.lsst.io/schemas/visit_image-1.1.0\n",
                "visit_image",
                "1.1.0",
            ),
            (
                "https://images.lsst.io/sch\temas/visit_image-1.1.0",
                "visit_image",
                "1.1.0",
            ),
            (
                "https://images.lsst.io/sch\r\nemas/visit_image-1.1.0",
                "visit_image",
                "1.1.0",
            ),
            ("https://images.lsst.io/schemas/vi'sit-1.0", "vi'sit", "1.0"),
        ] {
            let info = ArchiveInfo::from_schema_url(ArchiveFormat::Fits, url, Some(1))
                .unwrap_or_else(|e| panic!("{url:?}: {e}"));
            assert_eq!(
                (info.schema_name(), info.schema_version()),
                (name, version),
                "{url:?}"
            );
            assert_eq!(info.schema_url(), url);
            assert_eq!(info.format(), ArchiveFormat::Fits);
            assert_eq!(info.format_version(), Some(1));
        }

        let form = [
            "https://images.lsst.io/schemas//visit_image-1.1.0",
            "https://images.lsst.io/sche;mas/visit_image-1.1.0",
            "https://images.lsst.io/schemas;x/visit_image-1.1.0",
            "https://images.lsst.io/schem%61s/visit_image-1.1.0",
            "https://images.lsst.io/schemas/./visit_image-1.1.0",
            "https:///schemas/visit_image-1.1.0",
            "https://images.lsst.io/visit_image-1.1.0",
            "s3://images.lsst.io/schemas/visit_image-1.1.0",
            "file:///schemas/visit_image-1.1.0",
            "/schemas/visit_image-1.1.0",
            "visit_image-1.0.0",
            "",
            "https://images.lsst.io\\schemas\\visit_image-1.1.0",
            "https:images.lsst.io/schemas/visit_image-1.1.0",
            "https:/\t/images.lsst.io/schemas/visit_image-1.1.0",
            "https:/\t/images.lsst.io/schemas/visit%5fimage-1.1.0",
            "https://images.lsst.io/SCHEMAS/visit_image-1.1.0",
            "https://images.lsst.io/schemas",
            "https://images.lsst.io/schemas/",
            "https://images.lsst.io",
            "https://images.lsst.io/vi'sit-1.0",
        ];
        let name = [
            "https://images.lsst.io/schemas/visit_image-1.1.0/",
            "https://images.lsst.io/schemas/-1.1.0",
            "https://images.lsst.io/schemas/visit_image-",
            "https://images.lsst.io/schemas/visit_image",
        ];
        let parse = [
            (
                "https://[::ffff:1.2.3.04]/schemas/x-1.0",
                "'::ffff:1.2.3.04' does not appear to be an IPv4 or IPv6 address",
            ),
            (
                "https://[1::2:3:4:5:6:7:8]/schemas/x-1.0",
                "'1::2:3:4:5:6:7:8' does not appear to be an IPv4 or IPv6 address",
            ),
            (
                "https://[1.2.3.4]/schemas/x-1.0",
                "An IPv4 address cannot be in brackets",
            ),
            (
                "https://[v1.]/schemas/x-1.0",
                "IPvFuture address is invalid",
            ),
            ("https://a[::1]/schemas/x-1.0", "Invalid IPv6 URL"),
            (
                "https://images\u{ff0f}lsst.io/schemas/x-1.0",
                "netloc 'images\u{ff0f}lsst.io' contains invalid characters under NFKC normalization",
            ),
        ];
        let expected = form
            .iter()
            .map(|url| (*url, form_error(url)))
            .chain(name.iter().map(|url| (*url, name_error(url))))
            .chain(parse.iter().map(|(url, m)| (*url, (*m).to_owned())));
        for (url, message) in expected {
            match ArchiveInfo::from_schema_url(ArchiveFormat::Json, url, None) {
                Err(Error::Invalid(got)) => assert_eq!(got, message, "{url:?}"),
                other => panic!("{url:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn unknown_schemes_fail_the_form_check() {
        let url = "ftp://images.lsst.io/schemas/visit_image-1.1.0";
        match ArchiveInfo::from_schema_url(ArchiveFormat::Json, url, None) {
            Err(Error::Invalid(got)) => assert_eq!(got, form_error(url)),
            other => panic!("{other:?}"),
        }
    }
}
