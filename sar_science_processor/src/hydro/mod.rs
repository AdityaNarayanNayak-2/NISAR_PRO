//! Hydrology and agriculture toolkit (`nisar_hydro` binary): read any NISAR HDF5 layer or
//! GeoTIFF onto one grid, then water extent and occurrence, polarimetric indices, crop and
//! soil-moisture change indices from time series, and areas inside polygons.
//! Separate from the flood engine: nothing here changes the engine's output.
pub mod algo;
pub mod forest;
pub mod gunw;
pub mod h5;
pub mod ifg;
pub mod product;
pub mod qunwrap;
pub mod raster;
pub mod terrain;
pub mod view;
