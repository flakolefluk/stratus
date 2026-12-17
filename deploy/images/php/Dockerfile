# syntax=docker/dockerfile:1
# Stratus Laravel PHP base image: Nginx + PHP-FPM + Composer + Node.
#
# Build args:
#   PHP_VERSION   8.5 (default) or 8.6  -> ghcr.io/stratus/php:<version>-fpm-bookworm
#   NODE_VERSION  22 (default) or 24
#
# See deploy/images/php/README.md and docs/37-laravel-php-runtime-plan.md.

ARG PHP_VERSION=8.5
ARG NODE_VERSION=22

FROM php:${PHP_VERSION}-fpm-bookworm

ARG PHP_VERSION
ARG NODE_VERSION

LABEL org.opencontainers.image.title="Stratus PHP base image" \
      org.opencontainers.image.description="Nginx + PHP-FPM Laravel runtime base with Composer and Node" \
      org.opencontainers.image.source="https://github.com/flakolefluk/stratus" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.base.name="docker.io/library/php:${PHP_VERSION}-fpm-bookworm" \
      dev.stratus.runtime="php-laravel" \
      dev.stratus.php.version="${PHP_VERSION}" \
      dev.stratus.node.version="${NODE_VERSION}" \
      dev.stratus.user="1000:1000"

ENV DEBIAN_FRONTEND=noninteractive

RUN set -eux; \
    apt-get update; \
    apt-get install -y --no-install-recommends \
        ca-certificates \
        curl \
        git \
        gnupg \
        nginx \
        unzip \
        default-mysql-client \
        postgresql-client \
        libfreetype6-dev \
        libicu-dev \
        libjpeg62-turbo-dev \
        libpng-dev \
        libpq-dev \
        libzip-dev; \
    curl -fsSL "https://deb.nodesource.com/setup_${NODE_VERSION}.x" | bash -; \
    apt-get install -y --no-install-recommends nodejs; \
    docker-php-ext-configure gd --with-freetype --with-jpeg; \
    docker-php-ext-install -j"$(nproc)" \
        bcmath \
        exif \
        gd \
        intl \
        pcntl \
        pdo_mysql \
        pdo_pgsql \
        pgsql \
        zip; \
    pecl install redis; \
    docker-php-ext-enable redis; \
    php -r 'foreach (["bcmath","ctype","curl","dom","exif","fileinfo","gd","intl","mbstring","openssl","pcntl","pdo_mysql","pdo_pgsql","pgsql","redis","sodium","xml","zip","opcache"] as $e) { $loaded = $e === "opcache" ? extension_loaded("Zend OPcache") : extension_loaded($e); if (!$loaded) { fwrite(STDERR, "missing PHP extension: $e\n"); exit(1); } }'; \
    rm -rf /tmp/pear /var/lib/apt/lists/*

COPY --from=composer:2 /usr/bin/composer /usr/local/bin/composer

RUN groupadd --gid 1000 app \
    && useradd --uid 1000 --gid 1000 --create-home --home-dir /home/app --shell /bin/bash app \
    && mkdir -p /workspace/storage /workspace/bootstrap/cache \
    && chown -R 1000:1000 /workspace /home/app

RUN rm -f /usr/local/etc/php-fpm.d/www.conf /usr/local/etc/php-fpm.d/docker.conf /usr/local/etc/php-fpm.d/zz-docker.conf

COPY nginx.conf /etc/nginx/nginx.conf
COPY php-fpm.conf /usr/local/etc/php-fpm.d/zz-stratus.conf
COPY php.ini /usr/local/etc/php/conf.d/zz-stratus.ini
COPY php-entrypoint /usr/local/bin/php-entrypoint
RUN chmod 0755 /usr/local/bin/php-entrypoint

WORKDIR /workspace
USER 1000:1000
EXPOSE 8080
STOPSIGNAL SIGTERM
ENV PHP_RUNTIME=fpm
CMD ["/usr/local/bin/php-entrypoint"]
