# Image Bucket Manager

```bash
im
im [bucket] add
im [bucket] add photo.jpg
im [bucket] delete photo.jpg
im [bucket] list
im [bucket] list photo.jpg
```

A Rust library for efficiently managing images in S3-compatible storage buckets. This library provides functionality to:

- Process image files into multiple compressed variants (AVIF and WebP formats)
- Generate different size variants for responsive images
- Upload processed images to S3-compatible storage
- Maintain JSON metadata for each image
- Track images in a central YAML catalog
- Support configurable override policies for existing files
- Compute unique hashes for image deduplication

The library handles:

- Resizing images using high-quality Lanczos3 filtering
- Converting to modern image formats (AVIF and WebP) for optimal compression
- Generating a unique BLAKE3 hash for each image
- Managing metadata in both per-image JSON files and a centralized YAML catalog
- Configurable size variants with automatic aspect ratio preservation
- AWS S3 compatible storage integration
- Concurrent processing and uploading of image variants

Key features:

- Async/await support
- Error handling with custom error types
- Configurable image sizes and override policies
- Efficient image processing
- Automatic metadata management
