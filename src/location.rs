//! Where a photo's location lies (record 0032, PhotoMatch's record 0099): every tag ExifTool 13.55's
//! tables class in their family-2 group "Location" (`exiftool -listx`, read on 2026-12-05) that a
//! JPEG or a sidecar holds outside its maker notes. EXIF's whole GPS directory, which `edit` drops
//! as ExifTool's `-gps:all=` does, its date and time stamps with it; XMP's copies of it, with
//! `exif:GPSTimeStamp`; the place's name, in IPTC and XMP, as the MWG's City, State, Country and
//! Location, and IPTC's Extension's structures; and DJI's own position. Maker notes can't be edited
//! field by field, so a camera's own city, as Canon's home zone's, stays.

use xmp_toolkit::xmp_ns;

/// DJI's drones' own namespace.
const DJI: &str = "http://www.dji.com/drone-dji/1.0/";

/// XMP's properties of a location: namespace, prefix, name, and the group the reader gives them.
pub(crate) const XMP: [(&str, &str, &str, &str); 40] = [
    (xmp_ns::EXIF, "exif", "GPSVersionID", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSLatitude", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSLongitude", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSAltitudeRef", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSAltitude", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSTimeStamp", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSSatellites", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSStatus", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSMeasureMode", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSDOP", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSSpeedRef", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSSpeed", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSTrackRef", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSTrack", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSImgDirectionRef", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSImgDirection", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSMapDatum", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSDestLatitude", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSDestLongitude", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSDestBearingRef", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSDestBearing", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSDestDistanceRef", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSDestDistance", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSProcessingMethod", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSAreaInformation", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSDifferential", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSHPositioningError", "XMP-exif"),
    (xmp_ns::PHOTOSHOP, "photoshop", "City", "XMP-photoshop"),
    (xmp_ns::PHOTOSHOP, "photoshop", "State", "XMP-photoshop"),
    (xmp_ns::PHOTOSHOP, "photoshop", "Country", "XMP-photoshop"),
    (xmp_ns::IPTC_CORE, "Iptc4xmpCore", "Location", "XMP-Iptc4xmpCore"),
    (xmp_ns::IPTC_CORE, "Iptc4xmpCore", "CountryCode", "XMP-Iptc4xmpCore"),
    (xmp_ns::IPTC_EXT, "Iptc4xmpExt", "LocationCreated", "XMP-Iptc4xmpExt"),
    (xmp_ns::IPTC_EXT, "Iptc4xmpExt", "LocationShown", "XMP-Iptc4xmpExt"),
    (DJI, "drone-dji", "GpsLatitude", "XMP-drone-dji"),
    (DJI, "drone-dji", "GpsLongitude", "XMP-drone-dji"),
    // ExifTool's table lists DJI's misspelling too, as some drones write it.
    (DJI, "drone-dji", "GpsLongtitude", "XMP-drone-dji"),
    (DJI, "drone-dji", "Latitude", "XMP-drone-dji"),
    (DJI, "drone-dji", "Longitude", "XMP-drone-dji"),
    (DJI, "drone-dji", "AbsoluteAltitude", "XMP-drone-dji"),
];

/// IPTC's datasets of a place, in record 2: number, and the name the reader gives it.
pub(crate) const IPTC: [(u8, &str); 7] = [
    (26, "ContentLocationCode"),
    (27, "ContentLocationName"),
    (90, "City"),
    (92, "Sub-location"),
    (95, "Province-State"),
    (100, "Country-PrimaryLocationCode"),
    (101, "Country-PrimaryLocationName"),
];
