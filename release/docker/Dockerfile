# Millroom in a container: the page and its MCP server. bin/ARCH/millroom is the program with its files in it, made by
# release/bundle.sh. MASSO Link 3, for software V6, is not in the image: MASSO's terms do not allow passing it on. Millroom
# fetches it into /data when somebody presses the button. It needs glibc, so this is Debian and not Alpine, and MASSO makes
# it for x86-64 only: the arm64 image has no way to a machine with V6.
FROM docker.io/library/debian:trixie-slim
ARG TARGETARCH
ARG VERSION
LABEL org.opencontainers.image.title="Millroom" \
      org.opencontainers.image.description="See, check and follow a CNC cut before and while it happens" \
      org.opencontainers.image.source="https://github.com/jonatanjacobsson/millroom" \
      org.opencontainers.image.licenses="MIT" \
      org.opencontainers.image.version="$VERSION"
# luac checks Lua scripts for the controller, wget asks whether the server answers.
RUN apt-get update && apt-get install -y --no-install-recommends lua5.4 wget && rm -rf /var/lib/apt/lists/* \
 && ln -sf /usr/bin/luac5.4 /usr/bin/luac \
 && useradd -m -u 1000 millroom && mkdir /data && chown millroom:millroom /data
COPY bin/$TARGETARCH/millroom /usr/local/bin/millroom
COPY LICENSE THIRD_PARTY.md RUST_LICENSES.txt /usr/share/doc/millroom/
USER millroom
ENV MILLROOM_HOME=/data MILLROOM_MCP_COMMAND="docker exec -i millroom millroom mcp"
VOLUME /data
EXPOSE 8765
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s CMD wget -qO /dev/null http://127.0.0.1:8765/api/machine
ENTRYPOINT ["millroom"]
CMD ["serve", "--bind", "0.0.0.0"]
