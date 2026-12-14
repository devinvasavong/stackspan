ARG PACKAGE_ARCH=aarch64

FROM public.ecr.aws/amazonlinux/amazonlinux:2023-minimal

ARG PACKAGE_ARCH
ADD https://downloads.aws.com/aws-emulator/packages/aws-emulator/LTS/latest/aws-emulator-${PACKAGE_ARCH}.rpm /tmp/aws-emulator.rpm

RUN rpm -i /tmp/aws-emulator.rpm \
    && rm /tmp/aws-emulator.rpm \
    && mkdir -p /home/emulator \
    && chown 1000 /home/emulator

USER 1000
ENV HOME=/home/emulator
ENV EMULATOR_BIND_ADDRESS=0.0.0.0
ENV EMULATOR_TELEMETRY=off

ENTRYPOINT ["aws-emulator"]
