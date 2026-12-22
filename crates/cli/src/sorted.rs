//! JSON on one line, each object's keys in the order a `serde_json::Value` holds them: sorted,
//! as lode builds `serde_json` without `preserve_order`. Written straight from the value, as
//! going through a `Value` copies every word printed.

use serde::Serialize;
use serde_json::ser::{CompactFormatter, Formatter, Serializer};
use std::cell::RefCell;
use std::io::{self, Write};
use std::ops::Range;

/// `value` as JSON on one line.
pub fn to_vec<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<Vec<u8>> {
    let out = RefCell::new(Vec::new());
    let sorted = Sorted {
        out: &out,
        open: Vec::new(),
        fields: Vec::new(),
        keys: Vec::new(),
        copy: Vec::new(),
    };
    value.serialize(&mut Serializer::with_formatter(Out(&out), sorted))?;
    Ok(out.into_inner())
}

/// What is written so far: the `Serializer` adds to it, and `Sorted` puts an object's fields in
/// order when the object ends.
struct Out<'o>(&'o RefCell<Vec<u8>>);

impl Write for Out<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// `CompactFormatter`, with each object's fields put in the order of their keys when it ends.
/// A `Map` keeps a key given twice once; no object lode prints has one twice, as a struct
/// names each field once and a map holds each key once.
struct Sorted<'o> {
    out: &'o RefCell<Vec<u8>>,
    /// Where each open object's fields start in `fields`, and their keys in `keys`.
    open: Vec<(usize, usize)>,
    /// The open objects' fields.
    fields: Vec<Field>,
    /// Their keys as the `Map` compares them: an escape such as `\"` read back.
    keys: Vec<u8>,
    /// An object's fields as written, while they are put in order.
    copy: Vec<u8>,
}

/// A field of an open object: where it is in `out`, from its key to the end of its value, and
/// where its key is in `keys`.
struct Field {
    start: usize,
    end: usize,
    key: Range<usize>,
}

impl Formatter for Sorted<'_> {
    fn begin_object<W: ?Sized + Write>(&mut self, out: &mut W) -> io::Result<()> {
        self.open.push((self.fields.len(), self.keys.len()));
        CompactFormatter.begin_object(out)
    }

    fn begin_object_key<W: ?Sized + Write>(&mut self, out: &mut W, first: bool) -> io::Result<()> {
        CompactFormatter.begin_object_key(out, first)?;
        let start = self.out.borrow().len();
        let key = self.keys.len()..self.keys.len();
        self.fields.push(Field {
            start,
            end: start,
            key,
        });
        Ok(())
    }

    fn end_object_key<W: ?Sized + Write>(&mut self, out: &mut W) -> io::Result<()> {
        CompactFormatter.end_object_key(out)?;
        let written = self.out.borrow();
        if let Some(field) = self.fields.last_mut() {
            // The key just written, in its quotes: the `Serializer` writes every key as a string.
            let quoted = &written[field.start..];
            match quoted.contains(&b'\\') {
                true => {
                    let key: String = serde_json::from_slice(quoted).map_err(io::Error::other)?;
                    self.keys.extend_from_slice(key.as_bytes());
                }
                false => self.keys.extend_from_slice(&quoted[1..quoted.len() - 1]),
            }
            field.key.end = self.keys.len();
        }
        Ok(())
    }

    fn end_object_value<W: ?Sized + Write>(&mut self, out: &mut W) -> io::Result<()> {
        CompactFormatter.end_object_value(out)?;
        let end = self.out.borrow().len();
        if let Some(field) = self.fields.last_mut() {
            field.end = end;
        }
        Ok(())
    }

    fn end_object<W: ?Sized + Write>(&mut self, out: &mut W) -> io::Result<()> {
        // The `Serializer` ends only an object it began.
        if let Some((fields, keys)) = self.open.pop() {
            self.order(fields);
            self.fields.truncate(fields);
            self.keys.truncate(keys);
        }
        CompactFormatter.end_object(out)
    }
}

impl Sorted<'_> {
    /// Puts the fields from `fields[first]` on, the object that ends, in the order of their keys.
    fn order(&mut self, first: usize) {
        let Sorted {
            out,
            fields,
            keys,
            copy,
            ..
        } = self;
        let fields = &mut fields[first..];
        let key = |field: &Field| &keys[field.key.clone()];
        if fields.is_sorted_by(|a, b| key(a) <= key(b)) {
            return;
        }
        let at = fields[0].start;
        fields.sort_unstable_by(|a, b| key(a).cmp(key(b)));
        let mut out = out.borrow_mut();
        copy.clear();
        copy.extend_from_slice(&out[at..]);
        out.truncate(at);
        for (n, field) in fields.iter().enumerate() {
            if n > 0 {
                out.push(b',');
            }
            out.extend_from_slice(&copy[field.start - at..field.end - at]);
        }
    }
}
